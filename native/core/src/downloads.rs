//! Saves items from the web on the user's disk. A download goes on when its
//! collection is closed, but not when the app quits.
//!
//! Single items start at once. The items of a whole collection come one after
//! another. How soon each is requested is up to the site's limits either way,
//! behind what the viewer needs soon.
//!
//! A download that ended stays in the list for a moment, so the user can see
//! how it went.

use crate::collection::{Collection, Source};
use crate::web::broker::is_cancellation;
use crate::web::cache::CachedFile;
use crate::web::ErrorKind::{RateLimited, SignInRequired};
use crate::web::service::Notice;
use crate::web::source::name_for_type;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

const SHOWN_AFTER: Duration = Duration::from_millis(900);
const MAX_ATTEMPTS: usize = 10_000;
/// In bytes, with room for a number and an extension in the 255 that file
/// systems allow.
const MAX_NAME: usize = 220;

/// Matches `pv_download_state` in pixvitta.h.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued = 1,
    Active = 2,
    Complete = 3,
    Failed = 4,
}

impl State {
    fn ended(self) -> bool {
        matches!(self, State::Complete | State::Failed)
    }
}

/// A download as it was when it was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Names the download while the app runs. Never 0.
    pub id: u64,
    pub state: State,
}

struct Job {
    row: Row,
    source: Arc<Source>,
    place: usize,
    directory: PathBuf,
    /// Part of a whole collection.
    together: bool,
}

#[derive(Default)]
struct Jobs {
    list: Vec<Job>,
    last: u64,
    over: bool,
    /// How many files are being written.
    writing: usize,
}

/// Calls may come from any thread.
pub struct Downloads {
    jobs: Mutex<Jobs>,
    /// A file was written, or couldn't be.
    written: Condvar,
    /// Tells the UI that the list changed.
    notice: Arc<Notice>,
}

impl Downloads {
    pub fn new(notice: Arc<Notice>) -> Arc<Downloads> {
        Arc::new(Downloads { jobs: Mutex::default(), written: Condvar::new(), notice })
    }

    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Saves an item in a folder, which need not exist. One that is on its
    /// way already isn't saved twice. False if the item isn't from the web.
    pub fn start(self: &Arc<Self>, collection: &Collection, index: usize, directory: &Path) -> bool {
        let Some((source, place)) = web_item(collection, index) else {
            return false;
        };
        let item = source.id(place);
        let mut jobs = self.lock();
        let same = |job: &Job| !job.together && !job.row.state.ended() && job.source.id(job.place) == item;
        if jobs.over || jobs.list.iter().any(same) {
            return !jobs.over;
        }
        let id = jobs.add(source, place, directory, false);
        drop(jobs);
        self.run(id);
        true
    }

    /// Saves every item in a new folder inside `directory`, called what the
    /// collection is. False if a site doesn't want that, or if another
    /// collection is still being saved.
    pub fn start_all(self: &Arc<Self>, collection: &Collection, directory: &Path) -> bool {
        let mut jobs = self.lock();
        if jobs.over || jobs.whole_collection() || !collection.can_download_all() {
            return false;
        }
        let directory = directory.join(directory_name(&collection.title.to_string_lossy()));
        let items = (0..collection.count()).filter_map(|index| web_item(collection, index));
        let ids: Vec<_> = items.map(|(source, place)| jobs.add(source, place, &directory, true)).collect();
        drop(jobs);
        if let Some(first) = ids.first() {
            self.run(*first);
        }
        !ids.is_empty()
    }

    /// The downloads, oldest first, with what they are of.
    pub fn list(&self) -> (Vec<Row>, Collection) {
        let jobs = self.lock();
        let items = jobs.list.iter().map(|job| (job.source.clone(), job.place));
        (jobs.list.iter().map(|job| job.row).collect(), Collection::of(items))
    }

    /// Whether a whole collection is being saved.
    pub fn whole_collection(&self) -> bool {
        self.lock().whole_collection()
    }

    /// Starts no more, and waits for the files that are being written, which
    /// would be left half done. For when the app quits.
    pub fn finish(&self) {
        let mut jobs = self.lock();
        jobs.over = true;
        let done = self.written.wait_while(jobs, |jobs| jobs.writing > 0);
        drop(done);
    }

    /// Runs what writes a file, unless the app is quitting.
    fn write(&self, save: impl FnOnce() -> Result<PathBuf>) -> Result<PathBuf> {
        let mut jobs = self.lock();
        if jobs.over {
            return Err(ErrorKind::Interrupted.into());
        }
        jobs.writing += 1;
        drop(jobs);
        let saved = save();
        self.lock().writing -= 1;
        self.written.notify_all();
        saved
    }

    /// Forgets every download, and starts no more. For when the app quits.
    pub fn end(&self) {
        let mut jobs = self.lock();
        jobs.over = true;
        let gone = std::mem::take(&mut jobs.list);
        drop(jobs);
        // A source may be the last to use the web, whose end waits for the
        // downloads that are being written.
        drop(gone);
    }

    fn run(self: &Arc<Self>, id: u64) {
        let started = self.set(id, State::Active);
        let Some((source, place, directory)) = started else {
            return;
        };
        self.notice.give();
        let name = source.name(place).to_string_lossy().into_owned();
        let downloads = self.clone();
        let save = move |file: crate::web::Result<CachedFile>| {
            let stopped = file.as_ref().is_err_and(is_cancellation);
            // The site would refuse the others too.
            let refused = matches!(&file, Err(error) if matches!(error.kind, RateLimited | SignInRequired));
            let saved = file.map_err(Error::other).and_then(|file| {
                let name = file_name(&name_for_type(&name, &file.content_type));
                downloads.write(|| save(&file.path, &directory, &name))
            });
            match &saved {
                // Not a surprise: the app is quitting, or was rate limited.
                Err(error) if !stopped && error.kind() != ErrorKind::Interrupted => eprintln!("Pixvitta: could not download a file: {error}"),
                _ => {}
            }
            downloads.ended(id, if saved.is_ok() { State::Complete } else { State::Failed }, refused);
        };
        if let Some(page) = source.page() {
            page.use_file(place, save);
        }
    }

    fn set(&self, id: u64, state: State) -> Option<(Arc<Source>, usize, PathBuf)> {
        let mut jobs = self.lock();
        let job = jobs.list.iter_mut().find(|job| job.row.id == id)?;
        job.row.state = state;
        Some((job.source.clone(), job.place, job.directory.clone()))
    }

    /// `refused` says that the rest of a whole collection would fail as well,
    /// as far as it is from the same source.
    fn ended(self: &Arc<Self>, id: u64, state: State, refused: bool) {
        let mut jobs = self.lock();
        let Some(job) = jobs.list.iter_mut().find(|job| job.row.id == id) else {
            return;
        };
        job.row.state = state;
        let (source, together) = (job.source.clone(), job.together);
        let mut ended = vec![id];
        let mut next = None;
        for job in jobs.list.iter_mut().filter(|job| together && job.together && job.row.state == State::Queued) {
            if refused && Arc::ptr_eq(&job.source, &source) {
                job.row.state = State::Failed;
                ended.push(job.row.id);
            } else {
                next = next.or(Some(job.row.id));
            }
        }
        drop(jobs);
        match next {
            // Which gives notice of both.
            Some(next) => self.run(next),
            None => self.notice.give(),
        }
        let downloads = self.clone();
        if let Some(page) = source.page() {
            page.later(SHOWN_AFTER, move || {
                let mut jobs = downloads.lock();
                let gone: Vec<_> = jobs.list.extract_if(.., |job| ended.contains(&job.row.id)).collect();
                drop(jobs);
                drop(gone);
                downloads.notice.give();
            });
        }
    }
}

impl Jobs {
    fn add(&mut self, source: Arc<Source>, place: usize, directory: &Path, together: bool) -> u64 {
        self.last += 1;
        let row = Row { id: self.last, state: State::Queued };
        self.list.push(Job { row, source, place, directory: directory.to_path_buf(), together });
        self.last
    }

    fn whole_collection(&self) -> bool {
        self.list.iter().any(|job| job.together && !job.row.state.ended())
    }
}

fn web_item(collection: &Collection, index: usize) -> Option<(Arc<Source>, usize)> {
    let (member, place) = collection.place(index)?;
    let source = &collection.members[member].source;
    source.page().map(|_| (source.clone(), place))
}

/// Text as part of a path, on any system.
fn safe(text: &str) -> Option<String> {
    let unsafe_in_names = |c: char| c < ' ' || "<>:\"/\\|?*".contains(c);
    let text = text.replace(unsafe_in_names, "_");
    let trimmed = text.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn shorten(text: &str) -> &str {
    let mut end = text.len().min(MAX_NAME);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// What to call a file, from what its site calls it.
pub fn file_name(name: &str) -> String {
    let name = name.replace('\\', "/");
    let leaf = name.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let name = safe(leaf).unwrap_or_else(|| "media".into());
    if name.len() <= MAX_NAME {
        return name;
    }
    let (stem, extension) = split(&name);
    format!("{}{}", shorten(stem), shorten(extension))
}

fn directory_name(title: &str) -> String {
    let name = safe(shorten(title.trim()));
    name.unwrap_or_else(|| "Pixvitta Collection".into())
}

/// A name's stem, and its extension with the dot.
fn split(name: &str) -> (&str, &str) {
    let dot = name.rfind('.').filter(|dot| *dot > 0).unwrap_or(name.len());
    let split = if name.len() - dot > 10 { name.len() } else { dot };
    name.split_at(split)
}

/// Copies a file into a folder under the first of `name`, `name (1)`,
/// `name (2)` that is free. The copy has its name only once it is complete.
fn save(file: &Path, directory: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(directory)?;
    let unique = crate::library::new_id();
    let partial = directory.join(format!(".pixvitta-download-{}-{unique:x}.part", std::process::id()));
    let saved = copy(file, &partial).and_then(|()| {
        let path = reserve(directory, name)?;
        std::fs::rename(&partial, &path).inspect_err(|_| drop(std::fs::remove_file(&path)))?;
        Ok(path)
    });
    if saved.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    saved
}

/// Without the permissions the file has in the cache.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let mut output = std::fs::File::create_new(to)?;
    std::io::copy(&mut std::fs::File::open(from)?, &mut output)?;
    Ok(())
}

/// Makes an empty file where there is none, to be replaced. Every file system
/// can do this, unlike moving a file only if nothing is in its way.
fn reserve(directory: &Path, name: &str) -> Result<PathBuf> {
    let (stem, extension) = split(name);
    for attempt in 0..MAX_ATTEMPTS {
        let path = match attempt {
            0 => directory.join(name),
            _ => directory.join(format!("{stem} ({attempt}){extension}")),
        };
        match std::fs::File::create_new(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            result => return result.map(|_| path),
        }
    }
    Err(Error::new(ErrorKind::AlreadyExists, "every name is taken"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::{FakeWeb, Scratch};
    use crate::web::service::{Callback, Service};
    use std::ffi::c_void;
    use std::sync::mpsc;

    #[test]
    fn a_name_is_safe_on_any_system() {
        let names = [
            ("a/b\\c.png", "c.png"),
            ("what?.jpg", "what_.jpg"),
            ("..", "media"),
            ("dots. . ", "dots"),
            ("", "media"),
        ];
        for (name, safe) in names {
            assert_eq!(file_name(name), safe);
        }
        assert_eq!(directory_name(" AC/DC: live. "), "AC_DC_ live");
        assert_eq!(directory_name("..."), "Pixvitta Collection");
        let long = file_name(&format!("{}.webp", "あ".repeat(200)));
        assert!(long.len() < 240 && long.ends_with("あ.webp"));
    }

    #[test]
    fn a_file_never_replaces_another() {
        let scratch = Scratch::new("downloads-names");
        let file = scratch.0.join("cached");
        std::fs::write(&file, "new").unwrap();
        let directory = scratch.0.join("made/for it");
        let saved = || save(&file, &directory, "a.b.png").unwrap();
        assert_eq!(saved(), directory.join("a.b.png"));
        std::fs::write(directory.join("a.b.png"), "mine").unwrap();
        assert_eq!((saved(), saved()), (directory.join("a.b (1).png"), directory.join("a.b (2).png")));
        assert_eq!(std::fs::read(directory.join("a.b.png")).unwrap(), b"mine");
        assert_eq!(std::fs::read(directory.join("a.b (1).png")).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 3);
    }

    unsafe extern "C" fn tell(ctx: *mut c_void) {
        let _ = (*(ctx as *const mpsc::Sender<()>)).send(());
    }

    #[test]
    fn a_whole_thread_is_saved_after_it_is_closed() {
        let scratch = Scratch::new("downloads-thread");
        let transport = || {
            let fake = FakeWeb::new();
            let (_, media) = fake.add_thread(1100, 3);
            fake.route(&media[1], 404, "", "");
            fake.add_e_hentai_gallery(1200, 60);
            fake.route("https://e-hentai.org/s/abcdef/1200-1", 509, "", "");
            Ok(fake)
        };
        let (cache, lock) = (scratch.0.join("cache"), scratch.0.join("lock"));
        let service = Service::start(cache, lock, Arc::default(), transport, Arc::default(), Arc::default());
        let service = Arc::new(service.unwrap());
        let page = service.load("https://boards.4chan.org/g/thread/1100", false).unwrap();
        let thread = Collection::alone(Source::from_page(page));
        let names: Vec<_> = (0..3).map(|index| thread.name(index).unwrap().to_str().unwrap().to_string()).collect();
        let (sender, changes) = mpsc::channel::<()>();
        let notice = Arc::new(Notice::default());
        notice.set(Some(Callback { call: tell, ctx: &sender as *const _ as *mut c_void }));
        let downloads = Downloads::new(notice.clone());

        assert!(downloads.start_all(&thread, &scratch.0));
        assert!(!downloads.start_all(&thread, &scratch.0));
        let saved = scratch.0.join(directory_name(&thread.title.to_string_lossy()));
        drop(thread);
        let (rows, items) = downloads.list();
        assert_eq!((rows.len(), items.count(), items.name(2).unwrap().to_str().unwrap()), (3, 3, names[2].as_str()));
        drop(items);
        // Every row that ended, in the order they were seen to.
        let mut ended: Vec<Row> = Vec::new();
        while !downloads.list().0.is_empty() {
            changes.recv_timeout(Duration::from_secs(20)).unwrap();
            let rows = downloads.list().0.into_iter().filter(|row| row.state.ended());
            ended.extend(rows.filter(|row| !ended.contains(row)).collect::<Vec<_>>());
        }
        let states: Vec<_> = ended.iter().map(|row| row.state).collect();
        assert_eq!(states, [State::Complete, State::Failed, State::Complete]);
        let mut files: Vec<_> = std::fs::read_dir(saved).unwrap().map(|file| file.unwrap().file_name()).collect();
        files.sort();
        assert_eq!(files, [names[0].as_str(), names[2].as_str()]);

        // Once the site has had enough, the rest fails without being asked
        // for.
        let page = service.load("https://e-hentai.org/g/1200/abcdef1234/", false).unwrap();
        assert!(downloads.start_all(&Collection::alone(Source::from_page(page)), &scratch.0));
        while downloads.whole_collection() {
            changes.recv_timeout(Duration::from_secs(20)).unwrap();
        }
        let failed = downloads.list().0.iter().filter(|row| row.state == State::Failed).count();
        assert_eq!(failed, 60);
        notice.set(None);
    }
}
