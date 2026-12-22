//! The only thing that sends requests to a provider's site, so that no part
//! of the app can send more than the site allows.
//!
//! Each policy has a queue of its own, which sends one request at a time. A
//! request is over once its response has been read to the end and handled,
//! and then the queue waits for the policy's delay before the next one, also
//! when the request failed or was cancelled.
//!
//! The first HTTP 429 from any site halts every queue until the app restarts.
//! There is no retry and no cooldown: the user is told, and the app quits.

use super::transport::{Request, Response, Transport};
use super::{Error, ErrorKind, Result};
use futures_util::future::LocalBoxFuture;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::oneshot;

/// Which waiting request of a queue goes first. High and normal requests go
/// newest first, as the newest is what was just asked for; low ones go in
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
}

/// A group of requests a site limits together. The ID names the queue, so two
/// policies with one ID share it, and must have the same delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub id: &'static str,
    pub delay: Duration,
}

/// Refuses a request because whatever it belongs to is over.
pub type Guard = Rc<dyn Fn() -> Result<()>>;

pub struct Options {
    pub policy: Policy,
    pub request: Request,
    /// For the whole request, from when it is sent.
    pub timeout: Duration,
    /// Checked when the request's turn comes, and again when it is answered.
    pub guard: Option<Guard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Queued,
    Active,
    Done,
}

pub struct Task {
    queue: Rc<Queue>,
    state: Cell<State>,
    cancelled: Cell<bool>,
    priority: Cell<Priority>,
    /// Whether anyone still wants the result.
    needed: Box<dyn Fn() -> bool>,
    /// Sends the request and reports its result, once polled.
    work: RefCell<Option<LocalBoxFuture<'static, std::result::Result<(), RateLimited>>>>,
    /// Reports an error in place of a result.
    fail: Box<dyn Fn(Error)>,
    /// Ends the work while it is active.
    stop: RefCell<Option<oneshot::Sender<Error>>>,
}

impl Task {
    pub fn cancelled(&self) -> bool {
        self.cancelled.get()
    }

    /// On the wire, and going to finish.
    pub fn finishing(&self) -> bool {
        self.state.get() == State::Active && !self.cancelled.get()
    }
}

struct RateLimited;

struct Queue {
    policy: Policy,
    /// By priority.
    lanes: RefCell<[VecDeque<Rc<Task>>; 3]>,
    active: RefCell<Option<Rc<Task>>>,
    running: Cell<bool>,
}

impl Queue {
    fn next(&self) -> Option<Rc<Task>> {
        let [low, normal, high] = &mut *self.lanes.borrow_mut();
        high.pop_back()
            .or_else(|| normal.pop_back())
            .or_else(|| low.pop_front())
    }

    fn remove(&self, task: &Rc<Task>) {
        self.lanes.borrow_mut()[task.priority.get() as usize].retain(|other| !Rc::ptr_eq(other, task));
    }

    fn high_waiting(&self) -> bool {
        !self.lanes.borrow()[Priority::High as usize].is_empty()
    }
}

struct Inner {
    transport: Box<dyn Transport>,
    queues: RefCell<HashMap<&'static str, Rc<Queue>>>,
    halted: Cell<bool>,
    on_rate_limit: Box<dyn Fn()>,
}

#[derive(Clone)]
pub struct Broker(Rc<Inner>);

impl Broker {
    /// `on_rate_limit` is called once, at the first HTTP 429.
    pub fn new(transport: impl Transport + 'static, on_rate_limit: impl Fn() + 'static) -> Broker {
        Broker(Rc::new(Inner {
            transport: Box::new(transport),
            queues: RefCell::default(),
            halted: Cell::new(false),
            on_rate_limit: Box::new(on_rate_limit),
        }))
    }

    fn queue(&self, policy: Policy) -> Rc<Queue> {
        let mut queues = self.0.queues.borrow_mut();
        let queue = queues.entry(policy.id).or_insert_with(|| {
            Rc::new(Queue {
                policy,
                lanes: RefCell::default(),
                active: RefCell::default(),
                running: Cell::new(false),
            })
        });
        assert_eq!(
            queue.policy, policy,
            "a request policy was reused with a different delay"
        );
        queue.clone()
    }

    /// Queues a request. `handle` reads the response while the request still
    /// holds its queue. The future gives the result; the request goes ahead
    /// whether or not it is polled.
    pub fn request<T, Handled>(
        &self,
        options: Options,
        priority: Priority,
        needed: impl Fn() -> bool + 'static,
        handle: impl FnOnce(Response) -> Handled + 'static,
    ) -> (Rc<Task>, impl Future<Output = Result<T>>)
    where
        T: 'static,
        Handled: Future<Output = Result<T>> + 'static,
    {
        let (sender, receiver) = oneshot::channel();
        let sender = Rc::new(RefCell::new(Some(sender)));
        let report = move |result| {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(result);
            }
        };
        let fail = report.clone();
        let broker = self.clone();
        let Options {
            policy,
            request,
            timeout,
            guard,
        } = options;
        let work = async move {
            let guarded = || guard.as_ref().map_or(Ok(()), |guard| guard());
            let exchange = async {
                guarded()?;
                let response = broker.0.transport.send(request).await?;
                if response.status == 429 {
                    return Ok(None);
                }
                guarded()?;
                handle(response).await.map(Some)
            };
            match tokio::time::timeout(timeout, exchange).await {
                Ok(Ok(None)) => return Err(RateLimited),
                Ok(Ok(Some(value))) => report(Ok(value)),
                Ok(Err(error)) => report(Err(error)),
                Err(_) => report(Err(Error::unavailable("the site took too long to answer"))),
            }
            Ok(())
        };
        let queue = self.queue(policy);
        let task = Rc::new(Task {
            queue: queue.clone(),
            state: Cell::new(State::Queued),
            cancelled: Cell::new(false),
            priority: Cell::new(priority),
            needed: Box::new(needed),
            work: RefCell::new(Some(Box::pin(work))),
            fail: Box::new(move |error| fail(Err(error))),
            stop: RefCell::default(),
        });
        if self.0.halted.get() {
            finish(&task, Error::halted());
        } else {
            queue.lanes.borrow_mut()[priority as usize].push_back(task.clone());
            self.make_way(&queue);
            self.run(queue);
        }
        (task, async move {
            receiver.await.unwrap_or_else(|_| Err(Error::cancelled()))
        })
    }

    /// Moves a request that is still waiting.
    pub fn set_priority(&self, task: &Rc<Task>, priority: Priority) {
        if task.state.get() != State::Queued || task.priority.get() == priority {
            return;
        }
        task.queue.remove(task);
        task.priority.set(priority);
        task.queue.lanes.borrow_mut()[priority as usize].push_back(task.clone());
        self.make_way(&task.queue);
    }

    /// Gives up a request nobody wants. One that is waiting is never sent.
    /// One on the wire may finish, so that what it fetched is not wasted,
    /// unless high priority work is waiting behind it.
    pub fn abandon(&self, task: &Rc<Task>) {
        match task.state.get() {
            State::Queued => {
                task.queue.remove(task);
                task.cancelled.set(true);
                finish(task, Error::cancelled());
            }
            State::Active => self.make_way(&task.queue),
            State::Done => {}
        }
    }

    /// Ends the active request if it only holds up high priority work.
    fn make_way(&self, queue: &Queue) {
        let active = queue.active.borrow().clone();
        let Some(task) = active.filter(|task| queue.high_waiting() && !(task.needed)()) else {
            return;
        };
        let stop = task.stop.borrow_mut().take();
        if let Some(stop) = stop {
            task.cancelled.set(true);
            let _ = stop.send(Error::cancelled());
        }
    }

    /// Ends everything, now and later.
    pub fn halt(&self) {
        if self.0.halted.replace(true) {
            return;
        }
        let queues: Vec<_> = self.0.queues.borrow().values().cloned().collect();
        for queue in queues {
            let active = queue.active.borrow().clone();
            if let Some(stop) = active.and_then(|task| task.stop.borrow_mut().take()) {
                let _ = stop.send(Error::halted());
            }
            while let Some(task) = queue.next() {
                finish(&task, Error::halted());
            }
        }
    }

    fn run(&self, queue: Rc<Queue>) {
        if queue.running.replace(true) {
            return;
        }
        let broker = self.clone();
        tokio::task::spawn_local(async move {
            while let Some(task) = queue.next() {
                broker.perform(&queue, task).await;
                if broker.0.halted.get() {
                    break;
                }
                tokio::time::sleep(queue.policy.delay).await;
            }
            queue.running.set(false);
        });
    }

    async fn perform(&self, queue: &Queue, task: Rc<Task>) {
        let Some(work) = task.work.borrow_mut().take() else {
            return;
        };
        let (stop, stopped) = oneshot::channel();
        *task.stop.borrow_mut() = Some(stop);
        task.state.set(State::Active);
        *queue.active.borrow_mut() = Some(task.clone());
        let error = tokio::select! {
            biased;
            Ok(error) = stopped => Some(error),
            // The work is dropped with this statement, and what it had open
            // with it.
            done = work => done.err().map(|RateLimited| {
                self.halt();
                (self.0.on_rate_limit)();
                Error::halted()
            }),
        };
        *queue.active.borrow_mut() = None;
        *task.stop.borrow_mut() = None;
        task.state.set(State::Done);
        if let Some(error) = error {
            (task.fail)(error);
        }
    }
}

fn finish(task: &Task, error: Error) {
    task.state.set(State::Done);
    *task.work.borrow_mut() = None;
    (task.fail)(error);
}

/// Whether an error says nothing about the resource itself.
pub fn is_cancellation(error: &Error) -> bool {
    matches!(error.kind, ErrorKind::Cancelled | ErrorKind::Halted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::{self, settle, FakeWeb};
    use std::pin::Pin;

    const DELAY: Duration = Duration::from_secs(2);

    type Text = Pin<Box<dyn Future<Output = Result<String>>>>;

    /// Sends requests for paths, which all answer with their own name.
    struct Trial {
        fake: FakeWeb,
        broker: Broker,
    }

    fn url(path: &str) -> String {
        format!("https://example.invalid/{path}")
    }

    impl Trial {
        fn new(paths: &[&str]) -> Trial {
            let fake = FakeWeb::new();
            paths.iter().for_each(|path| fake.route(&url(path), 200, "", path));
            Trial {
                broker: fake.broker(),
                fake,
            }
        }

        fn submit_while(
            &self,
            needed: &Rc<Cell<bool>>,
            id: &'static str,
            path: &str,
            priority: Priority,
        ) -> (Rc<Task>, Text) {
            let (needed, request) = (needed.clone(), Request::get(url(path), "*/*"));
            let options = Options {
                policy: Policy { id, delay: DELAY },
                request,
                timeout: DELAY * 30,
                guard: None,
            };
            let (task, text) = self
                .broker
                .request(options, priority, move || needed.get(), |response| response.text());
            (task, Box::pin(text))
        }

        fn submit(&self, id: &'static str, path: &str, priority: Priority) -> (Rc<Task>, Text) {
            self.submit_while(&Rc::new(Cell::new(true)), id, path, priority)
        }

        fn sent(&self) -> Vec<String> {
            self.fake
                .requests()
                .iter()
                .map(|request| request.url.rsplit('/').next().unwrap().to_string())
                .collect()
        }
    }

    fn kind(result: Result<String>) -> ErrorKind {
        result.unwrap_err().kind
    }

    #[test]
    fn a_waiting_request_can_be_given_up_and_costs_no_pause() {
        fake::run(async {
            let trial = Trial::new(&["first", "obsolete", "selected"]);
            trial.fake.hold(&url("first"));
            let (_, first) = trial.submit("images", "first", Priority::Normal);
            settle().await;
            let (obsolete, cancelled) = trial.submit("images", "obsolete", Priority::Low);
            let (_, selected) = trial.submit("images", "selected", Priority::High);
            trial.broker.abandon(&obsolete);
            assert_eq!(kind(cancelled.await), ErrorKind::Cancelled);
            tokio::time::sleep(DELAY * 3).await;
            assert_eq!(trial.sent(), ["first"], "the pause starts after the response");
            trial.fake.let_go(&url("first"));
            assert_eq!(first.await.unwrap(), "first");
            let finished = tokio::time::Instant::now();
            assert_eq!(selected.await.unwrap(), "selected");
            assert_eq!(trial.fake.times()[1] - finished, DELAY);
            assert_eq!(trial.sent(), ["first", "selected"]);
        });
    }

    #[test]
    fn high_priority_ends_a_request_nobody_wants_and_still_waits_the_pause() {
        fake::run(async {
            let trial = Trial::new(&["background", "other", "selected"]);
            trial.fake.hold(&url("background"));
            let needed = Rc::new(Cell::new(true));
            let (task, background) = trial.submit_while(&needed, "images", "background", Priority::Low);
            settle().await;
            needed.set(false);
            trial.broker.abandon(&task);
            // Another queue is no reason to end it.
            trial.submit("pages", "other", Priority::High).1.await.unwrap();
            assert!(task.finishing() && trial.fake.dropped().is_empty());
            let (_, selected) = trial.submit("images", "selected", Priority::High);
            let ended = tokio::time::Instant::now();
            assert!(task.cancelled());
            assert_eq!(kind(background.await), ErrorKind::Cancelled);
            assert_eq!(trial.fake.dropped(), [url("background")]);
            assert_eq!(selected.await.unwrap(), "selected");
            assert_eq!(trial.fake.times()[2] - ended, DELAY);
        });
    }

    #[test]
    fn the_newest_request_goes_first_unless_its_priority_is_low() {
        fake::run(async {
            let paths = [
                "active", "low-1", "low-2", "normal-1", "normal-2", "high-1", "high-2", "lowered",
            ];
            let trial = Trial::new(&paths);
            trial.fake.hold(&url("active"));
            let mut all = vec![trial.submit("images", "active", Priority::Normal)];
            settle().await;
            for path in &paths[1..] {
                let priority = match path.split('-').next() {
                    Some("low") => Priority::Low,
                    Some("normal") => Priority::Normal,
                    _ => Priority::High,
                };
                all.push(trial.submit("images", path, priority));
            }
            trial.broker.set_priority(&all[7].0, Priority::Low);
            trial.fake.let_go(&url("active"));
            for (_, text) in all {
                text.await.unwrap();
            }
            let order = [
                "active", "high-2", "high-1", "normal-2", "normal-1", "low-1", "low-2", "lowered",
            ];
            assert_eq!(trial.sent(), order);
            let times = trial.fake.times();
            assert!(times[1..].windows(2).all(|pair| pair[1] - pair[0] >= DELAY));
        });
    }

    #[test]
    fn a_request_that_takes_too_long_fails_and_the_next_one_goes_on() {
        fake::run(async {
            let trial = Trial::new(&["stuck", "next"]);
            trial.fake.hold(&url("stuck"));
            let (_, stuck) = trial.submit("images", "stuck", Priority::Normal);
            let (_, next) = trial.submit("images", "next", Priority::Low);
            assert_eq!(kind(stuck.await), ErrorKind::Unavailable);
            assert_eq!(next.await.unwrap(), "next");
            let times = trial.fake.times();
            assert_eq!(times[1] - times[0], DELAY * 31);
        });
    }

    #[test]
    fn http_429_ends_every_request_for_good() {
        fake::run(async {
            let trial = Trial::new(&["active", "queued", "later"]);
            trial.fake.route(&url("limit"), 429, "", "");
            trial.fake.hold(&url("active"));
            let (_, active) = trial.submit("images", "active", Priority::Normal);
            settle().await;
            let (_, queued) = trial.submit("images", "queued", Priority::Normal);
            let (_, limited) = trial.submit("pages", "limit", Priority::Normal);
            for result in [limited, active, queued] {
                assert_eq!(kind(result.await), ErrorKind::Halted);
            }
            assert!(trial.fake.dropped().contains(&url("active")));
            assert_eq!(
                kind(trial.submit("thumbnails", "later", Priority::High).1.await),
                ErrorKind::Halted
            );
            tokio::time::sleep(DELAY * 10).await;
            assert_eq!(trial.sent(), ["active", "limit"]);
            assert_eq!(trial.fake.rate_limits(), 1);
        });
    }
}
