//! What a source fetches while it is being looked at: the item on screen, and
//! then the ones around it, one after another.
//!
//! The item on screen comes first, at high priority. Then five ahead and five
//! behind, at normal priority, and fifteen more ahead at low priority. It
//! never wraps around, and stops at the first failure.
//!
//! In a mix only one source has the item on screen. The others stand by: they
//! keep their place and what is around it, with nothing at high priority, as
//! the next step usually lands in one of them.

use super::acquire::{Acquisitions, Lease};
use super::broker::{is_cancellation, Priority};
use super::cache::CachedFile;
use super::source::Source;
use super::{Error, Result};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

const NEAR: usize = 5;
const FAR: usize = 20;

pub struct Viewing {
    acquisitions: Acquisitions,
    source: Rc<dyn Source>,
    selected: Cell<Option<usize>>,
    on_screen: Cell<bool>,
    over: Cell<bool>,
    /// Counts the prefetch runs; an older one stops.
    run: Cell<u64>,
    window: RefCell<BTreeMap<usize, Rc<Lease<CachedFile>>>>,
}

impl Viewing {
    pub fn new(acquisitions: Acquisitions, source: Rc<dyn Source>) -> Rc<Viewing> {
        Rc::new(Viewing {
            acquisitions,
            source,
            selected: Cell::new(None),
            on_screen: Cell::new(false),
            over: Cell::new(false),
            run: Cell::new(0),
            window: RefCell::default(),
        })
    }

    pub fn source(&self) -> &Rc<dyn Source> {
        &self.source
    }

    /// The item on screen, or None when nothing here is wanted.
    pub fn select(self: &Rc<Self>, index: Option<usize>) {
        self.place(index, true);
    }

    /// Another source has the screen. One that has no place yet starts at
    /// `index`.
    pub fn stand_by(self: &Rc<Self>, index: Option<usize>) {
        if let Some(index) = self.selected.get().or(index) {
            self.place(Some(index), false);
        }
    }

    /// Nobody will look at it again. Leases others hold stay good.
    pub fn end(self: &Rc<Self>) {
        self.select(None);
        self.over.set(true);
    }

    /// An item's file, for anyone but the prefetch.
    pub fn media(&self, index: usize, priority: Priority) -> Lease<CachedFile> {
        let source = self.source.clone();
        self.acquisitions
            .acquire(&self.source.media_key(index), priority, move |io| {
                source.load_media(index, io)
            })
    }

    pub fn thumbnail(&self, index: usize, priority: Priority) -> Option<Lease<CachedFile>> {
        let source = self.source.clone();
        let key = self.source.thumbnail_key(index)?;
        Some(
            self.acquisitions
                .acquire(&key, priority, move |io| source.load_thumbnail(index, io)),
        )
    }

    /// The address of an item, to share or to open in a browser.
    pub async fn link(&self, index: usize) -> Result<String> {
        let source = self.source.clone();
        let key = format!("{}:link", self.source.media_key(index));
        self.acquisitions
            .acquire(&key, Priority::High, move |io| source.load_link(index, io))
            .result()
            .await
    }

    fn place(self: &Rc<Self>, index: Option<usize>, on_screen: bool) {
        let on_screen = on_screen && index.is_some();
        let same = index == self.selected.get();
        if self.over.get() || (same && on_screen == self.on_screen.get()) || index >= Some(self.source.count()) {
            return;
        }
        // Coming back on screen at the same place keeps the prefetch going,
        // unless the item is gone and has to be fetched again.
        let restart = !same || index.is_some_and(|index| !self.window.borrow().contains_key(&index));
        self.selected.set(index);
        self.on_screen.set(on_screen);
        if restart {
            self.run.set(self.run.get() + 1);
        }
        // Take the new item before letting go of the old ones, so that work
        // they share is not dropped.
        let selected = index.map(|index| self.hold(index));
        let unwanted: Vec<_> = {
            let mut window = self.window.borrow_mut();
            let all = std::mem::take(&mut *window);
            let (kept, unwanted): (BTreeMap<_, _>, _) =
                all.into_iter().partition(|(item, _)| self.demand(*item).is_some());
            *window = kept;
            unwanted.into_values().collect()
        };
        let kept: Vec<_> = self
            .window
            .borrow()
            .iter()
            .map(|(item, lease)| (*item, lease.clone()))
            .collect();
        for (item, lease) in kept {
            if let Some(priority) = self.demand(item) {
                lease.set_priority(priority);
            }
        }
        // A prefetch may still hold one of these, so dropping isn't enough.
        unwanted.iter().for_each(|lease| lease.release());
        if let (true, Some(index), Some(selected)) = (restart, index, selected) {
            let (viewing, run) = (self.clone(), self.run.get());
            tokio::task::spawn_local(async move {
                if let Err(error) = viewing.prefetch(run, index, selected).await {
                    if !is_cancellation(&error) {
                        eprintln!("Pixvitta: stopped fetching ahead: {error}");
                    }
                }
            });
        }
    }

    /// How much an item is wanted, from where the selection is now.
    fn demand(&self, item: usize) -> Option<Priority> {
        let selected = self.selected.get()?;
        if item == selected {
            return Some(if self.on_screen.get() {
                Priority::High
            } else {
                Priority::Normal
            });
        }
        if item > selected {
            let ahead = item - selected;
            return (ahead <= FAR).then_some(if ahead <= NEAR { Priority::Normal } else { Priority::Low });
        }
        (selected - item <= NEAR).then_some(Priority::Normal)
    }

    fn hold(&self, index: usize) -> Rc<Lease<CachedFile>> {
        let held = self.window.borrow().get(&index).cloned();
        held.unwrap_or_else(|| {
            let lease = Rc::new(self.media(index, self.demand(index).unwrap_or(Priority::Low)));
            self.window.borrow_mut().insert(index, lease.clone());
            lease
        })
    }

    async fn settle(&self, index: usize, lease: Rc<Lease<CachedFile>>) -> Result<()> {
        let result = lease.result().await;
        if result.is_err() {
            // So that coming back to it tries again.
            let mut window = self.window.borrow_mut();
            if window.get(&index).is_some_and(|current| Rc::ptr_eq(current, &lease)) {
                window.remove(&index);
            }
        }
        result.map(|_| ())
    }

    async fn prefetch(&self, run: u64, index: usize, selected: Rc<Lease<CachedFile>>) -> Result<()> {
        self.settle(index, selected).await?;
        let ahead = |range: std::ops::RangeInclusive<usize>| range.map(move |offset| index + offset);
        let behind = (1..=NEAR).filter_map(|offset| index.checked_sub(offset));
        let order = ahead(1..=NEAR).chain(behind).chain(ahead(NEAR + 1..=FAR));
        for item in order.filter(|item| *item < self.source.count()) {
            if run != self.run.get() || self.over.get() {
                return Err(Error::cancelled());
            }
            self.settle(item, self.hold(item)).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::acquire::Io;
    use crate::web::broker::{Broker, Options, Policy};
    use crate::web::fake::{self, settle, FakeWeb};
    use crate::web::transport::Request;
    use crate::web::ErrorKind;
    use futures_util::future::LocalBoxFuture;
    use std::time::Duration;

    const POLICY: Policy = Policy {
        id: "images",
        delay: Duration::from_millis(100),
    };

    /// A source whose items are at `https://<name>.invalid/<index>`.
    struct Numbered {
        name: &'static str,
        count: usize,
    }

    fn url(name: &str, index: usize) -> String {
        format!("https://{name}.invalid/{index}")
    }

    fn request(url: String) -> Options {
        Options {
            policy: POLICY,
            request: Request::get(url, "*/*"),
            timeout: Duration::from_secs(60),
            guard: None,
        }
    }

    impl Source for Numbered {
        fn count(&self) -> usize {
            self.count
        }
        fn media_key(&self, index: usize) -> String {
            url(self.name, index)
        }
        fn load_media(&self, index: usize, io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
            let url = url(self.name, index);
            Box::pin(async move {
                let download = || io.download(&url, request(url.clone()), |_| Ok("image/png".into()));
                io.cached(&url, download).await
            })
        }
        fn thumbnail_key(&self, _index: usize) -> Option<String> {
            None
        }
        fn load_thumbnail(&self, _index: usize, _io: Io) -> LocalBoxFuture<'static, Result<CachedFile>> {
            unreachable!()
        }
        fn load_link(&self, _index: usize, _io: Io) -> LocalBoxFuture<'static, Result<String>> {
            unreachable!()
        }
    }

    struct Trial {
        fake: FakeWeb,
        broker: Broker,
        acquisitions: Acquisitions,
    }

    impl Trial {
        fn new(name: &str) -> Trial {
            let fake = FakeWeb::new();
            let broker = fake.broker();
            let acquisitions = Acquisitions::new(broker.clone(), Rc::new(fake.cache(&format!("viewing-{name}"))));
            Trial {
                fake,
                broker,
                acquisitions,
            }
        }

        fn open(&self, name: &'static str, count: usize) -> Rc<Viewing> {
            (0..count).for_each(|index| self.fake.image(&url(name, index)));
            Viewing::new(self.acquisitions.clone(), Rc::new(Numbered { name, count }))
        }

        /// Waits until nothing more is sent, and gives what was, in order.
        async fn sent(&self, name: &str) -> Vec<usize> {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let urls = self.fake.urls(&format!("{name}.invalid"));
            urls.iter()
                .map(|url| url.rsplit('/').next().unwrap().parse().unwrap())
                .collect()
        }
    }

    fn window(around: usize) -> Vec<usize> {
        let near = (around..=around + 5).chain((around - 5..around).rev());
        near.chain(around + 6..=around + 20).collect()
    }

    #[test]
    fn five_ahead_five_behind_and_then_fifteen_more_ahead() {
        fake::run(async {
            let trial = Trial::new("window");
            let viewing = trial.open("a", 100);
            viewing.select(Some(10));
            assert_eq!(trial.sent("a").await, window(10));
            // An item that has not been asked for yet has no place to go
            // back to.
            viewing.stand_by(Some(60));
            assert_eq!(trial.sent("a").await.len(), 26);
            for (selected, order) in [(0, [0, 1, 2]), (2, [2, 1, 0])] {
                let trial = Trial::new("ends");
                trial.open("b", 3).select(Some(selected));
                assert_eq!(trial.sent("b").await, order);
            }
        });
    }

    #[test]
    fn moving_on_keeps_a_request_that_is_still_wanted() {
        fake::run(async {
            let trial = Trial::new("overlap");
            let viewing = trial.open("a", 100);
            trial.fake.hold(&url("a", 11));
            viewing.select(Some(10));
            assert_eq!(trial.sent("a").await, [10, 11]);
            viewing.select(Some(11));
            trial.fake.let_go(&url("a", 11));
            viewing.media(11, Priority::High).result().await.unwrap();
            assert!(trial.fake.dropped().is_empty());
            let sent = trial.sent("a").await;
            assert_eq!(sent.iter().filter(|index| **index == 11).count(), 1);
        });
    }

    #[test]
    fn steps_in_quick_succession_fetch_only_around_the_last() {
        fake::run(async {
            let trial = Trial::new("steps");
            let viewing = trial.open("a", 100);
            viewing.select(Some(10));
            assert_eq!(trial.sent("a").await.len(), 26);
            // Nothing runs between these two.
            viewing.select(Some(40));
            viewing.select(Some(42));
            assert_eq!(trial.sent("a").await[26..], window(42));
        });
    }

    #[test]
    fn a_jump_ends_the_request_in_its_way() {
        fake::run(async {
            let trial = Trial::new("jump");
            let viewing = trial.open("a", 100);
            trial.fake.hold(&url("a", 0));
            viewing.select(Some(0));
            assert_eq!(trial.sent("a").await, [0]);
            viewing.select(Some(50));
            assert_eq!(trial.sent("a").await[1..], window(50));
            assert_eq!(trial.fake.dropped(), [url("a", 0)]);
        });
    }

    #[test]
    fn closing_a_source_stops_all_but_what_others_asked_for() {
        fake::run(async {
            let trial = Trial::new("end");
            let viewing = trial.open("a", 100);
            trial.fake.hold(&url("a", 10));
            viewing.select(Some(10));
            settle().await;
            let download = viewing.media(10, Priority::Low);
            viewing.end();
            trial.fake.let_go(&url("a", 10));
            download.result().await.unwrap();
            assert_eq!(trial.sent("a").await, [10]);
            assert!(trial.fake.dropped().is_empty());
        });
    }

    #[test]
    fn a_failure_stops_the_prefetch_until_the_item_is_selected_again() {
        fake::run(async {
            let trial = Trial::new("failure");
            let viewing = trial.open("a", 3);
            trial.fake.route(&url("a", 1), 200, "", "");
            viewing.select(Some(0));
            assert_eq!(trial.sent("a").await, [0, 1]);
            assert_eq!(
                viewing.media(1, Priority::High).result().await.unwrap_err().kind,
                ErrorKind::InvalidResponse
            );
            trial.fake.image(&url("a", 1));
            viewing.select(Some(1));
            assert_eq!(trial.sent("a").await, [0, 1, 1, 1, 2]);
        });
    }

    #[test]
    fn a_source_standing_by_keeps_its_place_behind_the_one_on_screen() {
        fake::run(async {
            let trial = Trial::new("mix");
            let (a, b) = (trial.open("a", 100), trial.open("b", 100));
            trial.fake.image("https://blocker.invalid/");
            trial.fake.hold("https://blocker.invalid/");
            let blocker = request("https://blocker.invalid/".into());
            let _blocker = trial
                .broker
                .request(blocker, Priority::Normal, || true, |response| response.text());
            settle().await;
            // b5, then a10, then back to b5, as stepping through a mix does.
            b.select(Some(5));
            a.select(Some(10));
            b.stand_by(None);
            b.select(Some(5));
            a.stand_by(None);
            trial.fake.let_go("https://blocker.invalid/");
            assert_eq!(trial.sent("a").await, window(10));
            assert_eq!(trial.sent("b").await, window(5));
            assert_eq!(trial.fake.requests()[1].url, url("b", 5));
        });
    }

    #[test]
    fn a_source_with_no_place_yet_stands_by_where_it_is_told() {
        fake::run(async {
            let trial = Trial::new("stand-by");
            let viewing = trial.open("a", 100);
            viewing.stand_by(Some(10));
            assert_eq!(trial.sent("a").await, window(10));
            viewing.stand_by(Some(60));
            assert_eq!(trial.sent("a").await.len(), 26);
        });
    }
}
