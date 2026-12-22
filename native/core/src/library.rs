//! What the app remembers between runs: the settings, what each folder
//! overrides, and the recent sources. One JSON file in the app's
//! configuration folder.
//!
//! A change to a setting saves to the app's settings. The settings that
//! depend on what is in a folder (`FolderSettings`) are also remembered by
//! the open folder, so the app's own are the default for folders that never
//! changed them.

use crate::collection::{self, Collection, Source};
use crate::folder::{self, OpenError, Options, Order};
use crate::view::MediaSize;
use crate::web::account::Account;
use crate::web::service::{Notice, Service};
use crate::web::source::is_web_location;
use crate::web::transport::Https;
use crate::web;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ffi::CString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

const FILE_NAME: &str = "library.json";
/// Apart from the rest, as only the user may read it.
const ACCOUNT_FILE_NAME: &str = "exhentai.json";
const MAX_RECENT: usize = 10;
const MAX_FOLDERS: usize = 1000;
/// Names the port the fake web answers on, for trying the app without
/// sending anything to a real site.
const TEST_PORT: &str = "PIXVITTA_TEST_WEB_PORT";

/// Matches `pv_layout` in pixvitta.h.
#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    #[default]
    Classic = 0,
    Immersive = 1,
}

/// Matches `pv_view_mode` in pixvitta.h.
#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViewMode {
    #[default]
    Single = 0,
    Continuous = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub file_order: Order,
    pub reverse_file_order: bool,
    pub include_hidden: bool,
    pub wrap_navigation: bool,
    pub layout: Layout,
    pub media_size: MediaSize,
    /// Only folders remember it. A folder that doesn't keeps the view that
    /// is showing.
    #[serde(skip)]
    pub view_mode: ViewMode,
    pub auto_hide_controls: bool,
    pub video_controls: bool,
    pub video_autoplay: bool,
    pub video_loop: bool,
    pub video_muted: bool,
    pub video_volume: f64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            file_order: Order::Name,
            reverse_file_order: false,
            include_hidden: false,
            wrap_navigation: true,
            layout: Layout::Classic,
            media_size: MediaSize::NativeOrSmaller,
            view_mode: ViewMode::Single,
            auto_hide_controls: false,
            video_controls: true,
            video_autoplay: false,
            video_loop: true,
            video_muted: false,
            video_volume: 1.0,
        }
    }
}

/// The settings a folder remembers. One it lacks follows the app's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct FolderSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    file_order: Option<Order>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reverse_file_order: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<Layout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    media_size: Option<MediaSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    view_mode: Option<ViewMode>,
}

impl FolderSettings {
    fn over(&self, settings: Settings) -> Settings {
        Settings {
            file_order: self.file_order.unwrap_or(settings.file_order),
            reverse_file_order: self.reverse_file_order.unwrap_or(settings.reverse_file_order),
            layout: self.layout.unwrap_or(settings.layout),
            media_size: self.media_size.unwrap_or(settings.media_size),
            view_mode: self.view_mode.unwrap_or(settings.view_mode),
            ..settings
        }
    }

    /// Takes on what differs between the settings.
    fn remember(&mut self, before: &Settings, after: &Settings) {
        fn note<T: PartialEq + Copy>(kept: &mut Option<T>, before: T, after: T) {
            if before != after {
                *kept = Some(after);
            }
        }
        note(&mut self.file_order, before.file_order, after.file_order);
        note(&mut self.reverse_file_order, before.reverse_file_order, after.reverse_file_order);
        note(&mut self.layout, before.layout, after.layout);
        note(&mut self.media_size, before.media_size, after.media_size);
        note(&mut self.view_mode, before.view_mode, after.view_mode);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RememberedFolder {
    location: String,
    settings: FolderSettings,
}

/// A source that was opened before.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    /// A folder's path, or an address.
    pub location: CString,
    pub title: CString,
    pub web: bool,
}

impl Recent {
    fn new(location: CString, title: Option<&str>) -> Recent {
        let web = location.to_str().is_ok_and(is_web_location);
        let title = title.map_or_else(|| collection::file_name(&location), collection::text);
        Recent { location, title, web }
    }

    /// A folder is stored as its path alone, as what to call it follows from
    /// that.
    fn from_stored(stored: &Value) -> Option<Recent> {
        let location = stored.as_str().or_else(|| stored.get("location")?.as_str())?;
        Some(Recent::new(CString::new(location).ok()?, stored.get("title").and_then(Value::as_str)))
    }

    fn stored(&self) -> Option<Value> {
        let location = self.location.to_str().ok()?;
        Some(match self.web {
            true => serde_json::json!({ "location": location, "title": self.title.to_str().ok()? }),
            false => location.into(),
        })
    }
}

#[derive(Debug)]
pub enum LoadError {
    Folder(OpenError),
    Web(web::Error),
}

impl From<OpenError> for LoadError {
    fn from(error: OpenError) -> LoadError {
        LoadError::Folder(error)
    }
}

impl From<web::Error> for LoadError {
    fn from(error: web::Error) -> LoadError {
        LoadError::Web(error)
    }
}

/// What the web needs, which starts when the first address is opened.
#[derive(Default)]
struct WebAccess {
    /// Where files from the web are kept while the app runs. None allows no
    /// web sources.
    cache: Option<PathBuf>,
    service: Mutex<Option<Arc<Service>>>,
    limited: Arc<AtomicBool>,
    /// No request may start any more, as the app is quitting.
    over: AtomicBool,
}

#[derive(Default)]
struct State {
    settings: Settings,
    /// In the order they last changed, oldest first.
    folders: Vec<RememberedFolder>,
    /// Newest first.
    recent: Vec<Recent>,
    /// The open folder. None if something else is open: only folders remember
    /// settings, and only ones whose path is UTF-8.
    open: Option<String>,
    changed: bool,
}

impl State {
    fn settings_for(&self, location: Option<&str>) -> Settings {
        let folder = self.folders.iter().find(|folder| Some(folder.location.as_str()) == location);
        folder.map_or(self.settings, |folder| folder.settings.over(self.settings))
    }
}

/// Calls may come from any thread.
pub struct Library {
    /// None keeps everything in memory only.
    file: Option<PathBuf>,
    state: Mutex<State>,
    web: WebAccess,
    pub account: Arc<Account>,
    /// Tells the UI that something here changed on its own.
    pub notice: Arc<Notice>,
}

impl Library {
    /// `directory` holds the app's configuration and need not exist. A
    /// missing or unreadable file, or a part of it, means the defaults.
    /// `web_cache` is for files from the web, and is emptied when it is used.
    pub fn open(directory: Option<&Path>, web_cache: Option<&Path>) -> Library {
        let file = directory.map(|directory| directory.join(FILE_NAME));
        let stored = file.as_ref().and_then(|file| std::fs::read(file).ok());
        let stored: Map<String, Value> = stored.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        let list = |name: &str| stored.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut settings: Settings = lenient(stored.get("settings"));
        settings.video_volume = settings.video_volume.clamp(0.0, 1.0);
        let folders = list("folders").into_iter().filter_map(|folder| {
            let location = folder.get("location")?.as_str()?.to_string();
            Some(RememberedFolder { location, settings: lenient(folder.get("settings")) })
        });
        let recent = list("recent").into_iter().filter_map(|stored| Recent::from_stored(&stored));
        let state = State {
            settings,
            folders: folders.collect(),
            recent: recent.take(MAX_RECENT).collect(),
            ..State::default()
        };
        let web = WebAccess { cache: web_cache.map(Path::to_path_buf), ..WebAccess::default() };
        let account = Account::open(directory.map(|directory| directory.join(ACCOUNT_FILE_NAME)));
        Library { file, state: Mutex::new(state), web, account: Arc::new(account), notice: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Loads a folder, or the folder a file is in, in the order it
    /// remembers, or what is at an address. Changes nothing here; pass the
    /// result to `show`.
    pub fn load(&self, location: &Path) -> Result<Collection, LoadError> {
        if let Some(address) = location.to_str().filter(|location| is_web_location(location)) {
            return Ok(Collection::from_page(self.web()?.load(address, false)?));
        }
        let folder = folder::location(location)?;
        Ok(Collection::from_folder(folder::open(location, self.scan_options(folder.to_str()))?))
    }

    /// Loads the open collection again. The item at `index` stays selected,
    /// or the one that took its place if it is gone.
    pub fn reload(&self, collection: &Collection, index: usize) -> Result<Collection, LoadError> {
        match &collection.source {
            Source::Folder(folder) => {
                let options = self.scan_options(folder.location.to_str().ok());
                Ok(Collection::from_folder(folder::refresh(folder, index, options)?))
            }
            Source::Web(page) => {
                let fresh = Collection::from_page(self.web()?.load(&page.location, true)?);
                Ok(fresh.select_as(collection, index))
            }
        }
    }

    /// The web, started if it wasn't yet.
    fn web(&self) -> web::Result<Arc<Service>> {
        let mut service = self.web.service.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.web.over.load(Ordering::SeqCst) {
            return Err(web::Error::halted());
        }
        if let Some(service) = &*service {
            return Ok(service.clone());
        }
        let cache = self.web.cache.clone();
        let cache = cache.ok_or_else(|| web::Error::unavailable("there is no folder for files from the web"))?;
        let test_port = std::env::var(TEST_PORT).ok().and_then(|port| port.parse().ok());
        let transport = move || Https::new(test_port);
        let started = Service::start(cache, self.account.clone(), transport, self.web.limited.clone(), self.notice.clone())?;
        Ok(service.insert(Arc::new(started)).clone())
    }

    /// Whether a site refused a request for coming too soon. Nothing is
    /// sent any more until the app restarts.
    pub fn limited(&self) -> bool {
        self.web.limited.load(Ordering::SeqCst)
    }

    /// Ends every request, now and later. Loads that are waiting return.
    pub fn halt(&self) {
        self.web.over.store(true, Ordering::SeqCst);
        if let Some(service) = &*self.web.service.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            service.halt();
        }
    }

    fn scan_options(&self, location: Option<&str>) -> Options {
        let settings = self.lock().settings_for(location);
        Options {
            order: settings.file_order,
            reverse: settings.reverse_file_order,
            include_hidden: settings.include_hidden,
        }
    }

    /// Makes a collection the open one: its folder's settings take effect, and
    /// it goes to the front of the recent sources unless it was already open.
    pub fn show(&self, collection: &Collection) {
        let mut state = self.lock();
        let folder = collection.folder().and_then(|folder| folder.location.to_str().ok()).map(str::to_string);
        if folder.is_some() && folder == state.open {
            return;
        }
        // A source without a view mode of its own keeps the one showing.
        state.settings.view_mode = state.settings_for(state.open.as_deref()).view_mode;
        let title = collection.title.to_str().ok().filter(|_| collection.folder().is_none());
        let recent = Recent::new(collection.location.clone(), title);
        // One whose path isn't UTF-8 can't be stored.
        if recent.stored().is_some() && state.recent.first() != Some(&recent) {
            state.recent.retain(|other| other.location != recent.location);
            state.recent.insert(0, recent);
            state.recent.truncate(MAX_RECENT);
            state.changed = true;
        }
        state.open = folder;
    }

    /// The settings in effect: the app's, with what the open folder
    /// remembers on top.
    pub fn settings(&self) -> Settings {
        let state = self.lock();
        state.settings_for(state.open.as_deref())
    }

    /// Takes on the settings that differ from the ones in effect.
    pub fn change_settings(&self, settings: Settings) {
        let mut state = self.lock();
        let before = state.settings_for(state.open.as_deref());
        let video_volume = if settings.video_volume.is_finite() { settings.video_volume.clamp(0.0, 1.0) } else { before.video_volume };
        let after = Settings { video_volume, ..settings };
        if after == before {
            return;
        }
        // What the folder overrides and didn't change stays the folder's.
        let app = state.settings;
        let pick = |before: Settings, after: Settings| Settings {
            file_order: if after.file_order == before.file_order { app.file_order } else { after.file_order },
            reverse_file_order: if after.reverse_file_order == before.reverse_file_order {
                app.reverse_file_order
            } else {
                after.reverse_file_order
            },
            layout: if after.layout == before.layout { app.layout } else { after.layout },
            media_size: if after.media_size == before.media_size { app.media_size } else { after.media_size },
            view_mode: if after.view_mode == before.view_mode { app.view_mode } else { after.view_mode },
            ..after
        };
        state.settings = pick(before, after);
        if let Some(location) = state.open.clone() {
            let position = state.folders.iter().position(|folder| folder.location == location);
            let mut folder = match position {
                Some(position) => state.folders[position].clone(),
                None => RememberedFolder { location, settings: FolderSettings::default() },
            };
            let kept = folder.settings;
            folder.settings.remember(&before, &after);
            if folder.settings != kept {
                if let Some(position) = position {
                    state.folders.remove(position);
                }
                state.folders.push(folder);
                let excess = state.folders.len().saturating_sub(MAX_FOLDERS);
                state.folders.drain(..excess);
            }
        }
        state.changed = true;
    }

    pub fn recent_count(&self) -> usize {
        self.lock().recent.len()
    }

    /// Hands `read` a recent source, newest first. The text stays where it is
    /// until the list changes, though the list around it may move.
    pub fn recent<T>(&self, index: usize, read: impl FnOnce(&Recent) -> T) -> Option<T> {
        self.lock().recent.get(index).map(read)
    }

    pub fn forget_recent(&self, index: usize) {
        let mut state = self.lock();
        if index < state.recent.len() {
            state.recent.remove(index);
            state.changed = true;
        }
    }

    /// Writes what changed since the last save, if anything did. A failed
    /// save is tried again by the next one.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut state = self.lock();
        if !state.changed {
            return Ok(());
        }
        let recent: Vec<_> = state.recent.iter().filter_map(Recent::stored).collect();
        let stored = serde_json::json!({ "settings": state.settings, "recent": recent, "folders": state.folders });
        // Through a temporary file, so a crash midway leaves the old one
        // whole. Its name is this process's own, as another may be saving.
        let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
        if let Some(directory) = file.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let mut output = std::fs::File::create(&temporary)?;
        output.write_all(format!("{stored:#}\n").as_bytes())?;
        output.sync_all()?;
        std::fs::rename(&temporary, file)?;
        state.changed = false;
        Ok(())
    }
}

/// Reads what it can of a stored object: a field that is missing, or whose
/// value is not valid, has its default.
fn lenient<T: DeserializeOwned + Default>(stored: Option<&Value>) -> T {
    let mut kept = Map::new();
    for (name, value) in stored.and_then(Value::as_object).into_iter().flatten() {
        let mut candidate = kept.clone();
        candidate.insert(name.clone(), value.clone());
        if serde_json::from_value::<T>(Value::Object(candidate.clone())).is_ok() {
            kept = candidate;
        }
    }
    serde_json::from_value(Value::Object(kept)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let path = std::env::temp_dir().join(format!("pixvitta-library-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            for folder in ["one", "two"] {
                std::fs::create_dir_all(path.join(folder)).unwrap();
            }
            Fixture(path)
        }

        fn library(&self) -> Library {
            Library::open(Some(&self.0.join("config")), None)
        }

        fn show(&self, library: &Library, name: &str) {
            library.show(&library.load(&self.0.join(name)).ok().unwrap());
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_remembers_what_changed_while_it_was_open() {
        let fixture = Fixture::new("folders");
        let library = fixture.library();
        fixture.show(&library, "one");
        library.change_settings(Settings { file_order: Order::Size, ..library.settings() });
        library.change_settings(Settings { view_mode: ViewMode::Continuous, ..library.settings() });
        // The change is the app's default too, and the view stays as it is.
        fixture.show(&library, "two");
        assert_eq!(library.settings().file_order, Order::Size);
        assert_eq!(library.settings().view_mode, ViewMode::Continuous);
        library.change_settings(Settings { file_order: Order::Random, view_mode: ViewMode::Single, ..library.settings() });
        fixture.show(&library, "one");
        assert_eq!(library.settings().file_order, Order::Size);
        // Changing something else doesn't make a folder's order the app's.
        library.change_settings(Settings { video_muted: true, ..library.settings() });
        library.save().unwrap();

        let library = fixture.library();
        assert_eq!(library.settings().file_order, Order::Random);
        assert!(library.settings().video_muted);
        assert_eq!(library.settings().view_mode, ViewMode::Single);
        fixture.show(&library, "one");
        assert_eq!((library.settings().file_order, library.settings().view_mode), (Order::Size, ViewMode::Continuous));
    }

    #[test]
    fn recent_folders_are_newest_first() {
        let fixture = Fixture::new("recent");
        let library = fixture.library();
        for name in ["one", "two", "one"] {
            fixture.show(&library, name);
        }
        library.save().unwrap();
        let library = fixture.library();
        let recent = |library: &Library| -> Vec<String> {
            library.lock().recent.iter().map(|recent| recent.title.to_str().unwrap().to_string()).collect()
        };
        assert_eq!(recent(&library), ["one", "two"]);
        library.forget_recent(0);
        assert_eq!(recent(&library), ["two"]);
    }

    #[test]
    fn a_damaged_file_loses_only_what_is_damaged() {
        let fixture = Fixture::new("damaged");
        let config = fixture.0.join("config");
        std::fs::create_dir_all(&config).unwrap();
        let text = r#"{"settings": {"layout": "sideways", "videoLoop": false, "videoVolume": 7}, "recent": [3, "/a", {"location": "https://nhentai.net/g/1/", "title": "One"}], "folders": 1}"#;
        std::fs::write(config.join(FILE_NAME), text).unwrap();
        let library = fixture.library();
        let expected = Settings { video_loop: false, ..Settings::default() };
        assert_eq!(library.settings(), expected);
        let recent = |index| library.recent(index, |recent| (recent.title.to_str().unwrap().to_string(), recent.web));
        assert_eq!((recent(0), recent(1), recent(2)), (Some(("a".into(), false)), Some(("One".into(), true)), None));
        std::fs::write(config.join(FILE_NAME), "{").unwrap();
        assert_eq!(fixture.library().settings(), Settings::default());
    }
}
