//! The web thread, and what the rest of the app asks of it. Everything here
//! can be used from any thread.

use super::account::Account;
use super::broker::{Broker, Priority};
use super::cache::{Cache, CachedFile};
use super::source::{Item, Loaded, Web};
use super::transport::Transport;
use super::viewing::Viewing;
use super::{Error, ErrorKind, Result};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::{mpsc as jobs, oneshot};

/// A function of the UI's that is told something has happened. It is called
/// on any thread, and must return quickly without calling into the core.
#[derive(Clone, Copy)]
pub struct Callback {
    pub call: unsafe extern "C" fn(ctx: *mut c_void),
    pub ctx: *mut c_void,
}

// The UI promises the function can be called from any thread.
unsafe impl Send for Callback {}

/// A callback the UI can take back. Once it has, it is not called again.
#[derive(Default)]
pub struct Notice(Mutex<Option<Callback>>);

impl Notice {
    pub fn set(&self, callback: Option<Callback>) {
        *lock(&self.0) = callback;
    }

    pub fn give(&self) {
        // Called while locked, so that `set` waits for a call to return.
        if let Some(callback) = *lock(&self.0) {
            unsafe { (callback.call)(callback.ctx) };
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What lives on the web thread.
struct Here {
    web: Web,
    open: RefCell<HashMap<u64, Rc<Viewing>>>,
    opened: Cell<u64>,
}

type Job = Box<dyn FnOnce(Rc<Here>) + Send>;

pub struct Service {
    jobs: Mutex<Option<jobs::UnboundedSender<Job>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Service {
    /// Starts the web thread, keeping files in `cache` and holding `lock` (see
    /// `Cache::open`). `limited` is set, and `notice` given, when a site
    /// refuses a request for coming too soon. `transport` is made on the
    /// thread.
    pub fn start<Sent: Transport + 'static>(
        cache: PathBuf,
        lock: PathBuf,
        account: Arc<Account>,
        transport: impl FnOnce() -> Result<Sent> + Send + 'static,
        limited: Arc<AtomicBool>,
        notice: Arc<Notice>,
    ) -> Result<Service> {
        let (jobs, mut queue) = jobs::unbounded_channel::<Job>();
        let (started, start) = mpsc::channel();
        let run = move || {
            let set_up = || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
                let runtime = runtime.map_err(|error| Error::unavailable(format!("no web thread: {error}")))?;
                let cache = Cache::open(&cache, &lock).map_err(|error| Error::unavailable(format!("no web cache: {error}")))?;
                let cache = cache.ok_or_else(|| Error::new(ErrorKind::Busy, "another running app uses the web"))?;
                // The transport needs a runtime to be there.
                let transport = runtime.block_on(async { transport() })?;
                let on_rate_limit = move || {
                    limited.store(true, Ordering::SeqCst);
                    notice.give();
                };
                Ok((runtime, Web::new(Broker::new(transport, on_rate_limit), cache, account)))
            };
            let (runtime, web) = match set_up() {
                Ok(ready) => ready,
                Err(error) => return drop(started.send(Err(error))),
            };
            let _ = started.send(Ok(()));
            let here = Rc::new(Here { web, open: RefCell::default(), opened: Cell::new(0) });
            tokio::task::LocalSet::new().block_on(&runtime, async move {
                while let Some(job) = queue.recv().await {
                    job(here.clone());
                }
            });
        };
        let thread = std::thread::Builder::new().name("web".into()).spawn(run);
        let thread = thread.map_err(|error| Error::unavailable(format!("no web thread: {error}")))?;
        start.recv().unwrap_or_else(|_| Err(Error::unavailable("the web thread ended")))?;
        Ok(Service { jobs: Mutex::new(Some(jobs)), thread: Mutex::new(Some(thread)) })
    }

    fn run(&self, job: impl FnOnce(Rc<Here>) + Send + 'static) {
        if let Some(jobs) = &*lock(&self.jobs) {
            let _ = jobs.send(Box::new(job));
        }
    }

    /// Loads a source, and waits for it. Not for the UI's own thread.
    pub fn load(self: &Arc<Service>, location: &str, refresh: bool) -> Result<Page> {
        let (sender, receiver) = mpsc::channel();
        let location = location.to_string();
        self.run(move |here| {
            tokio::task::spawn_local(async move {
                let result = here.web.load(&location, refresh).await;
                let _ = sender.send(result.map(|loaded| {
                    let Loaded { provider, location, title, origin, can_download_all, items, selected, viewing } = loaded;
                    let id = here.opened.replace(here.opened.get() + 1);
                    here.open.borrow_mut().insert(id, viewing);
                    (id, provider, location, title, origin, can_download_all, items, selected)
                }));
            });
        });
        let result = receiver.recv().unwrap_or_else(|_| Err(Error::halted()))?;
        let (id, provider, location, title, origin, can_download_all, items, selected) = result;
        let service = self.clone();
        Ok(Page { provider, location, title, origin, can_download_all, items, selected, id, service })
    }

    /// Ends every request, now and later. Loads that are waiting return.
    pub fn halt(&self) {
        self.run(|here| here.web.halt());
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // The thread ends once nothing can send it jobs.
        lock(&self.jobs).take();
        if let Some(thread) = lock(&self.thread).take() {
            // Dropped by its own work, it can't wait for that to end.
            if tokio::runtime::Handle::try_current().is_err() {
                let _ = thread.join();
            }
        }
    }
}

/// A source as it was when it was loaded.
pub struct Page {
    pub provider: &'static str,
    pub location: String,
    pub title: String,
    pub origin: String,
    pub can_download_all: bool,
    pub items: Vec<Item>,
    pub selected: usize,
    id: u64,
    service: Arc<Service>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Media,
    Thumbnail,
    /// The item's address on the web, instead of a file.
    Link,
    /// The file, for the user to give to another app.
    Copy,
}

/// What a fetch brings.
#[derive(Clone, Debug)]
pub enum Fetched {
    File(CachedFile),
    Link(String),
}

impl Page {
    fn with_viewing(&self, act: impl FnOnce(&Rc<Viewing>) + Send + 'static) {
        let id = self.id;
        self.service.run(move |here| {
            let viewing = here.open.borrow().get(&id).cloned();
            if let Some(viewing) = viewing {
                act(&viewing);
            }
        });
    }

    /// The item on screen, or none. What is around it is fetched too.
    pub fn select(&self, index: Option<usize>) {
        self.with_viewing(move |viewing| viewing.select(index));
    }

    /// Another source has the screen. One without a place yet takes `index`.
    pub fn stand_by(&self, index: Option<usize>) {
        self.with_viewing(move |viewing| viewing.stand_by(index));
    }

    /// Gets an item's file. `done` is called once, when there is a result,
    /// unless the fetch is dropped first.
    pub fn fetch(&self, index: usize, part: Part, done: Option<Callback>) -> Fetch {
        let (stop, stopped) = oneshot::channel();
        let state = Arc::new(FetchState::default());
        state.done.set(done);
        let fetch = Fetch { state: state.clone(), stop: Some(stop) };
        self.with_viewing(move |viewing| {
            // What is on screen and around it has its priority from the
            // viewing, which wants it too.
            let lease = match part {
                Part::Media => Some(viewing.media(index, Priority::Low)),
                Part::Copy => Some(viewing.media(index, Priority::Normal)),
                Part::Thumbnail => viewing.thumbnail(index, Priority::Normal),
                Part::Link => None,
            };
            let viewing = viewing.clone();
            tokio::task::spawn_local(async move {
                let fetching = async {
                    match lease {
                        Some(lease) => lease.result().await.map(Fetched::File),
                        None if part == Part::Link => viewing.link(index).await.map(Fetched::Link),
                        None => Err(Error::new(ErrorKind::NotFound, "the item has no thumbnail")),
                    }
                };
                tokio::select! {
                    biased;
                    _ = stopped => {}
                    result = fetching => {
                        *lock(&state.result) = Some(result);
                        state.done.give();
                    }
                }
            });
        });
        fetch
    }

    /// Gets an item's file for `act`, which runs on a thread where it can
    /// take its time. It comes after what the viewer needs soon.
    pub fn use_file(&self, index: usize, act: impl FnOnce(Result<CachedFile>) + Send + 'static) {
        self.with_viewing(move |viewing| {
            let lease = viewing.media(index, Priority::Low);
            tokio::task::spawn_local(async move {
                let file = lease.result().await;
                let _ = tokio::task::spawn_blocking(move || act(file)).await;
            });
        });
    }

    /// Calls `act` on the web thread after some time.
    pub fn later(&self, time: Duration, act: impl FnOnce() + Send + 'static) {
        self.service.run(move |_| {
            tokio::task::spawn_local(async move {
                tokio::time::sleep(time).await;
                act();
            });
        });
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let id = self.id;
        self.service.run(move |here| {
            let viewing = here.open.borrow_mut().remove(&id);
            if let Some(viewing) = viewing {
                viewing.end();
            }
        });
    }
}

#[derive(Default)]
struct FetchState {
    result: Mutex<Option<Result<Fetched>>>,
    done: Notice,
}

/// Wants an item's file until it is dropped.
pub struct Fetch {
    state: Arc<FetchState>,
    stop: Option<oneshot::Sender<()>>,
}

impl Fetch {
    /// None while it is on its way.
    pub fn result(&self) -> Option<Result<Fetched>> {
        lock(&self.state.result).clone()
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.state.done.set(None);
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::{FakeWeb, Scratch};

    unsafe extern "C" fn tell(ctx: *mut c_void) {
        let _ = (*(ctx as *const mpsc::Sender<()>)).send(());
    }

    struct Trial {
        service: Arc<Service>,
        limited: Arc<AtomicBool>,
        location: String,
        // Outlives the service, which uses it.
        #[allow(dead_code)]
        scratch: Scratch,
    }

    /// A service over a web with one thread of four files.
    fn start(name: &str, change: impl FnOnce(&FakeWeb, &[String]) + Send + 'static) -> Trial {
        let scratch = Scratch::new(&format!("service-{name}"));
        let limited = Arc::new(AtomicBool::new(false));
        let transport = move || {
            let fake = FakeWeb::new();
            let (_, media) = fake.add_thread(1100, 4);
            change(&fake, &media);
            Ok(fake)
        };
        let (cache, lock) = (scratch.0.join("web"), scratch.0.join("lock"));
        let service = Service::start(cache, lock, Arc::default(), transport, limited.clone(), Arc::default()).unwrap();
        let location = "https://boards.4chan.org/g/thread/1100".into();
        Trial { service: Arc::new(service), limited, location, scratch }
    }

    /// Waits for a fetch as a UI does.
    fn wait(page: &Page, index: usize, part: Part) -> Result<CachedFile> {
        let (sender, receiver) = mpsc::channel::<()>();
        let done = Callback { call: tell, ctx: &sender as *const _ as *mut c_void };
        let fetch = page.fetch(index, part, Some(done));
        receiver.recv_timeout(Duration::from_secs(20)).unwrap();
        match fetch.result().unwrap()? {
            Fetched::File(file) => Ok(file),
            Fetched::Link(link) => panic!("{link} is not a file"),
        }
    }

    #[test]
    fn a_source_loads_and_its_items_can_be_fetched_from_another_thread() {
        let trial = start("fetch", |_, _| {});
        let page = trial.service.load(&trial.location, false).unwrap();
        assert_eq!((page.title.as_str(), page.items.len()), ("Sample thread", 4));
        page.select(Some(0));
        let file = wait(&page, 0, Part::Media).unwrap();
        assert!(std::fs::read_to_string(file.path).unwrap().ends_with("1100001.png"));
        wait(&page, 1, Part::Thumbnail).unwrap();
        assert_eq!(trial.service.load("https://example.invalid/", false).err().unwrap().kind, ErrorKind::UnsupportedLocation);
    }

    #[test]
    fn a_rate_limit_is_told_and_ends_what_waits() {
        let trial = start("limit", |fake, media| fake.route(&media[0], 429, "", ""));
        let page = trial.service.load(&trial.location, false).unwrap();
        assert_eq!(wait(&page, 0, Part::Media).unwrap_err().kind, ErrorKind::Halted);
        assert!(trial.limited.load(Ordering::SeqCst));
        assert_eq!(wait(&page, 1, Part::Thumbnail).unwrap_err().kind, ErrorKind::Halted);
    }

    #[test]
    fn quitting_does_not_wait_for_a_site() {
        let trial = start("quit", |fake, _| fake.hold("https://a.4cdn.org/g/thread/1100.json"));
        let (service, location) = (trial.service.clone(), trial.location.clone());
        let load = std::thread::spawn(move || service.load(&location, false).err().map(|error| error.kind));
        trial.service.halt();
        assert_eq!(load.join().unwrap(), Some(ErrorKind::Halted));
    }

    #[test]
    fn only_one_app_uses_the_web_at_a_time() {
        let trial = start("busy", |_, _| {});
        let (cache, lock) = (trial.scratch.0.join("web"), trial.scratch.0.join("lock"));
        let second = Service::start(cache, lock, Arc::default(), || Ok(FakeWeb::new()), Arc::default(), Arc::default());
        assert_eq!(second.err().unwrap().kind, ErrorKind::Busy);
    }
}
