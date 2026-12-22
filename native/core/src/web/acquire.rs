//! Shares the work of getting one resource, such as an image or the index
//! page many images need, among everyone who wants it at the time.
//!
//! Whoever wants a resource holds a `Lease` on it. The work runs at the
//! highest priority among its leases. When the last lease goes, whatever has
//! not been sent yet never is; `Broker::abandon` says what happens to a
//! request already on the wire. Work nobody wants never sends a further one.

use super::broker::{Broker, Options, Priority, Task};
use super::cache::{Cache, CachedFile};
use super::transport::Response;
use super::{Error, Result};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;
use tokio::sync::Notify;

struct Inner {
    broker: Broker,
    cache: Rc<Cache>,
    entries: RefCell<HashMap<String, Rc<Acquisition>>>,
    /// Numbers the claims.
    claims: Cell<u64>,
}

#[derive(Clone)]
pub struct Acquisitions(Rc<Inner>);

struct Acquisition {
    key: String,
    consumers: RefCell<HashMap<u64, Priority>>,
    tasks: RefCell<Vec<Rc<Task>>>,
    /// Other resources this one is waiting for.
    dependencies: RefCell<HashMap<u64, Rc<Claim>>>,
    result: RefCell<Option<Result<Rc<dyn Any>>>>,
    done: Notify,
}

impl Acquisition {
    fn priority(&self) -> Priority {
        self.consumers.borrow().values().copied().max().unwrap_or(Priority::Low)
    }

    fn needed(&self) -> bool {
        !self.consumers.borrow().is_empty()
    }

    fn check_needed(&self) -> Result<()> {
        if self.needed() {
            Ok(())
        } else {
            Err(Error::cancelled())
        }
    }
}

/// One consumer's hold on an acquisition.
struct Claim {
    all: Acquisitions,
    entry: Rc<Acquisition>,
    id: u64,
    released: Cell<bool>,
    let_go: Notify,
}

impl Claim {
    fn release(&self) {
        if !self.released.replace(true) {
            self.entry.consumers.borrow_mut().remove(&self.id);
            self.let_go.notify_waiters();
            self.all.reconcile(&self.entry);
        }
    }

    fn set_priority(&self, priority: Priority) {
        if !self.released.get() {
            self.entry.consumers.borrow_mut().insert(self.id, priority);
            self.all.reconcile(&self.entry);
        }
    }
}

/// Wants a resource until it is dropped.
pub struct Lease<T> {
    claim: Rc<Claim>,
    resource: PhantomData<T>,
}

impl<T: Clone + 'static> Lease<T> {
    /// The resource, or why there is none. Can be asked more than once, and
    /// by several at a time.
    pub async fn result(&self) -> Result<T> {
        let let_go = self.claim.let_go.notified();
        let done = self.claim.entry.done.notified();
        if self.claim.released.get() {
            return Err(Error::cancelled());
        }
        if self.claim.entry.result.borrow().is_none() {
            tokio::select! {
                biased;
                () = let_go => return Err(Error::cancelled()),
                () = done => {}
            }
        }
        match self.claim.entry.result.borrow().as_ref() {
            Some(Ok(value)) => Ok(value
                .downcast_ref::<T>()
                .expect("one key names one type of resource")
                .clone()),
            Some(Err(error)) => Err(error.clone()),
            None => Err(Error::cancelled()),
        }
    }

    pub fn set_priority(&self, priority: Priority) {
        self.claim.set_priority(priority);
    }

    /// Stops wanting it before the lease is dropped.
    pub fn release(&self) {
        self.claim.release();
    }
}

impl<T> Drop for Lease<T> {
    fn drop(&mut self) {
        self.claim.release();
    }
}

impl Acquisitions {
    pub fn new(broker: Broker, cache: Rc<Cache>) -> Acquisitions {
        Acquisitions(Rc::new(Inner {
            broker,
            cache,
            entries: RefCell::default(),
            claims: Cell::new(0),
        }))
    }

    /// Joins the work on `key`, or starts it with `load`. The key must say
    /// everything that makes the resource what it is.
    pub fn acquire<T, Loading>(&self, key: &str, priority: Priority, load: impl FnOnce(Io) -> Loading) -> Lease<T>
    where
        T: Clone + 'static,
        Loading: Future<Output = Result<T>> + 'static,
    {
        let id = self.0.claims.replace(self.0.claims.get() + 1);
        // Work whose request was cancelled is going to fail; don't join it.
        let doomed = |entry: &Rc<Acquisition>| entry.tasks.borrow().iter().any(|task| task.cancelled());
        let existing = self.0.entries.borrow().get(key).filter(|entry| !doomed(entry)).cloned();
        let started = existing.is_none();
        let entry = existing.unwrap_or_else(|| {
            let entry = Rc::new(Acquisition {
                key: key.to_string(),
                consumers: RefCell::default(),
                tasks: RefCell::default(),
                dependencies: RefCell::default(),
                result: RefCell::default(),
                done: Notify::new(),
            });
            self.0.entries.borrow_mut().insert(key.to_string(), entry.clone());
            entry
        });
        entry.consumers.borrow_mut().insert(id, priority);
        if started {
            let loading = load(Io {
                all: self.clone(),
                entry: entry.clone(),
            });
            let (all, entry) = (self.clone(), entry.clone());
            tokio::task::spawn_local(async move {
                let result = loading.await.map(|value| Rc::new(value) as Rc<dyn Any>);
                all.forget(&entry);
                *entry.result.borrow_mut() = Some(result);
                entry.done.notify_waiters();
            });
        } else {
            self.reconcile(&entry);
        }
        let claim = Claim {
            all: self.clone(),
            entry,
            id,
            released: Cell::new(false),
            let_go: Notify::new(),
        };
        Lease {
            claim: Rc::new(claim),
            resource: PhantomData,
        }
    }

    fn forget(&self, entry: &Rc<Acquisition>) {
        let mut entries = self.0.entries.borrow_mut();
        if entries
            .get(&entry.key)
            .is_some_and(|current| Rc::ptr_eq(current, entry))
        {
            entries.remove(&entry.key);
        }
    }

    /// Brings the work in line with who wants it now.
    fn reconcile(&self, entry: &Rc<Acquisition>) {
        let tasks = entry.tasks.borrow().clone();
        let dependencies: Vec<_> = entry.dependencies.borrow().values().cloned().collect();
        if entry.needed() {
            let priority = entry.priority();
            tasks.iter().for_each(|task| self.0.broker.set_priority(task, priority));
            dependencies
                .iter()
                .for_each(|dependency| dependency.set_priority(priority));
            return;
        }
        dependencies.iter().for_each(|dependency| dependency.release());
        tasks.iter().for_each(|task| self.0.broker.abandon(task));
        // A request that is going to finish can still be joined.
        if !tasks.iter().any(|task| task.finishing()) {
            self.forget(entry);
        }
    }
}

/// How the work on a resource reaches the network and the cache.
#[derive(Clone)]
pub struct Io {
    all: Acquisitions,
    entry: Rc<Acquisition>,
}

impl Io {
    /// Sends a request through the broker, at the priority of whoever wants
    /// the resource. `handle` reads the response.
    pub async fn request<T: 'static, Handled>(
        &self,
        options: Options,
        handle: impl FnOnce(Response) -> Handled + 'static,
    ) -> Result<T>
    where
        Handled: Future<Output = Result<T>> + 'static,
    {
        self.entry.check_needed()?;
        let entry = self.entry.clone();
        let (task, result) = self
            .all
            .0
            .broker
            .request(options, self.entry.priority(), move || entry.needed(), handle);
        self.entry.tasks.borrow_mut().push(task.clone());
        let result = result.await;
        self.entry.tasks.borrow_mut().retain(|other| !Rc::ptr_eq(other, &task));
        result
    }

    /// The cached file, or the one `load` puts there.
    pub async fn cached<Loading>(&self, key: &str, load: impl FnOnce() -> Loading) -> Result<CachedFile>
    where
        Loading: Future<Output = Result<CachedFile>>,
    {
        if let Some(file) = self.all.0.cache.find(key) {
            return Ok(file);
        }
        self.entry.check_needed()?;
        load().await
    }

    /// Downloads a file into the cache. `check` gives its MIME type, or says
    /// what is wrong with the response.
    pub async fn download(
        &self,
        key: &str,
        options: Options,
        check: impl FnOnce(&Response) -> Result<String> + 'static,
    ) -> Result<CachedFile> {
        let (cache, key) = (self.all.0.cache.clone(), key.to_string());
        self.request(options, move |response| async move {
            let content_type = check(&response)?;
            cache.store(&key, content_type, response).await
        })
        .await
    }

    /// Puts a file made here into the cache.
    pub fn store(&self, key: &str, content_type: &str, bytes: &[u8]) -> Result<CachedFile> {
        self.all.0.cache.store_bytes(key, content_type.to_string(), bytes)
    }

    /// Another resource this one needs, shared with everyone who needs it.
    pub async fn share<T, Loading>(&self, key: &str, load: impl FnOnce(Io) -> Loading) -> Result<T>
    where
        T: Clone + 'static,
        Loading: Future<Output = Result<T>> + 'static,
    {
        self.entry.check_needed()?;
        let lease = self.all.acquire(key, self.entry.priority(), load);
        let id = lease.claim.id;
        self.entry.dependencies.borrow_mut().insert(id, lease.claim.clone());
        let result = lease.result().await;
        self.entry.dependencies.borrow_mut().remove(&id);
        let value = result?;
        self.entry.check_needed()?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::broker::Policy;
    use crate::web::fake::{self, settle, FakeWeb};
    use crate::web::transport::Request;
    use crate::web::ErrorKind;
    use std::time::Duration;

    fn url(path: &str) -> String {
        format!("https://example.invalid/{path}")
    }

    /// A web where every path answers with its own name. "pages/..." has a
    /// queue of its own.
    fn setup(name: &str, paths: &[&str]) -> (FakeWeb, Broker, Acquisitions) {
        let fake = FakeWeb::new();
        paths.iter().for_each(|path| fake.route(&url(path), 200, "", path));
        let broker = fake.broker();
        let all = Acquisitions::new(broker.clone(), Rc::new(fake.cache(&format!("acquire-{name}"))));
        (fake, broker, all)
    }

    fn options(path: &str) -> Options {
        let id = if path.starts_with("pages/") { "pages" } else { "images" };
        let policy = Policy {
            id,
            delay: Duration::from_millis(100),
        };
        Options {
            policy,
            request: Request::get(url(path), "*/*"),
            timeout: Duration::from_secs(60),
            guard: None,
        }
    }

    async fn text(io: Io, path: &'static str) -> Result<String> {
        io.request(options(path), |response| response.text()).await
    }

    fn sent(fake: &FakeWeb) -> Vec<String> {
        fake.requests()
            .iter()
            .map(|request| request.url.replace("https://example.invalid/", ""))
            .collect()
    }

    #[test]
    fn a_download_keeps_what_the_viewer_left() {
        fake::run(async {
            let (fake, _, all) = setup("shared", &["image"]);
            fake.hold(&url("image"));
            let viewing = all.acquire("image", Priority::Normal, |io| text(io, "image"));
            let download = all.acquire("image", Priority::Low, |io| text(io, "image"));
            settle().await;
            viewing.release();
            assert_eq!(viewing.result().await.unwrap_err().kind, ErrorKind::Cancelled);
            fake.let_go(&url("image"));
            assert_eq!(download.result().await.unwrap(), "image");
            assert_eq!(sent(&fake), ["image"]);
            assert!(fake.dropped().is_empty());
        });
    }

    #[test]
    fn work_nobody_wants_finishes_its_request_and_sends_no_other() {
        fake::run(async {
            let (fake, _, all) = setup("orphan", &["pages/html", "image"]);
            fake.hold(&url("pages/html"));
            let lease = all.acquire("image", Priority::Normal, |io| async move {
                text(io.clone(), "pages/html").await?;
                text(io, "image").await
            });
            settle().await;
            drop(lease);
            fake.let_go(&url("pages/html"));
            settle().await;
            assert!(fake.dropped().is_empty());
            assert_eq!(sent(&fake), ["pages/html"]);
        });
    }

    #[test]
    fn what_others_need_too_outlives_one_of_them_and_takes_the_highest_priority() {
        fake::run(async {
            let (fake, broker, all) = setup("index", &["pages/blocker", "pages/index", "pages/competing"]);
            fake.hold(&url("pages/blocker"));
            let direct = |path: &str| {
                broker
                    .request(options(path), Priority::Normal, || true, |response| response.text())
                    .1
            };
            let blocker = direct("pages/blocker");
            let load = |io: Io| async move { io.share("index", |io| text(io, "pages/index")).await };
            let prefetch = all.acquire("media", Priority::Low, load);
            let thumbnail = all.acquire("thumbnail", Priority::Normal, load);
            settle().await;
            prefetch.release();
            let competing = direct("pages/competing");
            thumbnail.set_priority(Priority::High);
            fake.let_go(&url("pages/blocker"));
            blocker.await.unwrap();
            assert_eq!(thumbnail.result().await.unwrap(), "pages/index");
            competing.await.unwrap();
            assert_eq!(sent(&fake), ["pages/blocker", "pages/index", "pages/competing"]);
        });
    }

    #[test]
    fn coming_back_to_what_was_cancelled_starts_over() {
        fake::run(async {
            let (fake, _, all) = setup("again", &["old", "selected"]);
            fake.hold(&url("old"));
            let old = all.acquire("old", Priority::Low, |io| text(io, "old"));
            settle().await;
            let selected = all.acquire("selected", Priority::High, |io| text(io, "selected"));
            settle().await;
            assert!(fake.dropped().is_empty(), "someone still wants it");
            old.release();
            let again = all.acquire("old", Priority::Normal, |io| text(io, "old"));
            assert_eq!(selected.result().await.unwrap(), "selected");
            assert_eq!(fake.dropped(), [url("old")]);
            fake.let_go(&url("old"));
            assert_eq!(again.result().await.unwrap(), "old");
            assert_eq!(sent(&fake), ["old", "selected", "old"]);
        });
    }

    #[test]
    fn a_download_that_is_cut_short_leaves_nothing_in_the_cache() {
        fake::run(async {
            let (fake, _, all) = setup("partial", &["other"]);
            fake.route(&url("file"), 200, "image/png", "a whole file");
            fake.hold(&url("file"));
            let load = |io: Io| async move {
                let download = || io.download("file", options("file"), |_| Ok("image/png".into()));
                io.cached("file", download).await
            };
            let lease = all.acquire("file", Priority::Low, load);
            settle().await;
            lease.release();
            let in_a_hurry = all.acquire("other", Priority::High, |io| text(io, "other"));
            in_a_hurry.result().await.unwrap();
            assert_eq!(fake.dropped().len(), 1);
            assert!(all.0.cache.find("file").is_none());
            fake.let_go(&url("file"));
            let file = all.acquire("file", Priority::Low, load).result().await.unwrap();
            assert_eq!(std::fs::read_to_string(&file.path).unwrap(), "a whole file");
            assert_eq!(all.0.cache.find("file"), Some(file));
        });
    }
}
