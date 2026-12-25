//! What the app remembers between runs: the settings, what each folder
//! overrides, and the recent sources (`recents`). One JSON file in the app's
//! configuration folder.
//!
//! A change to a setting saves to the app's settings. The settings that
//! depend on what is in a folder (`FolderSettings`) are also remembered by
//! the open folder, so the app's own are the default for folders that never
//! changed them.

use crate::collection::{Collection, Content, Member, Source};
use crate::downloads::Downloads;
use crate::electron;
use crate::folder::{self, OpenError, Options, Order};
use crate::lock;
use crate::recents::{Recent, Recents};
use crate::view::MediaSize;
use crate::web::account::Account;
use crate::web::service::{Notice, Service};
use crate::web::source::is_web_location;
use crate::web::transport::Https;
use crate::web;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ffi::{CString, OsStr};
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

const FILE_NAME: &str = "library.json";
/// Apart from the rest, as only the user may read it.
const ACCOUNT_FILE_NAME: &str = "exhentai.json";
const MAX_FOLDERS: usize = 1000;
/// Names the port the fake web answers on, for trying the app without
/// sending anything to a real site. The app then uses a cache and a lock of
/// its own, named like the given ones with `.test` added.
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
    pub glow_effects: bool,
    pub video_controls: bool,
    pub video_autoplay: bool,
    pub video_loop: bool,
    pub video_muted: bool,
    pub video_volume: f64,
    /// How large the whole interface is: two steps make it 1.2 times larger,
    /// as in the Electron app.
    pub interface_zoom: i32,
}

impl Settings {
    /// With what is out of range brought back into it. The interface goes from
    /// a quarter to five times its size.
    fn limited(self) -> Settings {
        Settings {
            video_volume: self.video_volume.clamp(0.0, 1.0),
            interface_zoom: self.interface_zoom.clamp(-15, 17),
            ..self
        }
    }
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
            glow_effects: false,
            video_controls: true,
            video_autoplay: false,
            video_loop: true,
            video_muted: false,
            video_volume: 1.0,
            interface_zoom: 0,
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

#[derive(Clone, Debug)]
pub enum LoadError {
    Folder(OpenError),
    Web(web::Error),
    /// The source is already in the collection it is added to.
    AlreadyThere,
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
    /// Where files from the web are kept while the app runs, and the file it
    /// locks meanwhile. Without both there are no web sources.
    cache: Option<PathBuf>,
    lock: Option<PathBuf>,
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
    recents: Recents,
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
    pub downloads: Arc<Downloads>,
    /// Tells the UI that something here changed on its own.
    pub notice: Arc<Notice>,
}

impl Library {
    /// `directory` holds the app's configuration and need not exist. A
    /// missing or unreadable file, or a part of it, means the defaults.
    /// `web_cache` is for files from the web, and is emptied when it is used.
    /// `web_lock` is the file that lets one app at a time use the web.
    /// Without a file yet, the library starts with what the Electron app has in
    /// its own folder, `electron`. That alone is nothing to save: until something
    /// changes, the next start takes it over again.
    pub fn open(
        directory: Option<&Path>,
        web_cache: Option<&Path>,
        web_lock: Option<&Path>,
        electron: Option<&Path>,
    ) -> Library {
        let file = directory.map(|directory| directory.join(FILE_NAME));
        let stored = file.as_ref().map(std::fs::read);
        let first_start = matches!(&stored, Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound);
        let imported = electron.filter(|_| first_start).and_then(electron::library);
        let stored: Map<String, Value> = imported
            .or_else(|| serde_json::from_slice(&stored?.ok()?).ok())
            .unwrap_or_default();
        let list = |name: &str| stored.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
        let settings = lenient::<Settings>(stored.get("settings")).limited();
        let folders = list("folders").into_iter().filter_map(|folder| {
            let location = folder.get("location")?.as_str()?.to_string();
            Some(RememberedFolder { location, settings: lenient(folder.get("settings")) })
        });
        let state = State {
            settings,
            folders: folders.collect(),
            recents: Recents::from_stored(&list("recent")),
            ..State::default()
        };
        let (cache, lock) = (web_cache.map(Path::to_path_buf), web_lock.map(Path::to_path_buf));
        let web = WebAccess { cache, lock, ..WebAccess::default() };
        let account = Account::open(directory.map(|directory| directory.join(ACCOUNT_FILE_NAME)));
        let notice = Arc::default();
        let downloads = Downloads::new(Arc::clone(&notice));
        Library { file, state: Mutex::new(state), web, account: Arc::new(account), downloads, notice }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Loads a folder, or the folder a file is in, in the order it
    /// remembers, or what is at an address. Changes nothing here; pass the
    /// result to `show`.
    pub fn load(&self, location: &Path) -> Result<Collection, LoadError> {
        let folder = if is_address(location) { None } else { Some(folder::location(location)?) };
        let options = self.scan_options(folder.as_deref().and_then(Path::to_str));
        Ok(Collection::alone(self.load_source(location, options)?))
    }

    fn load_source(&self, location: &Path, options: Options) -> Result<Source, LoadError> {
        match location.to_str().filter(|_| is_address(location)) {
            Some(address) => Ok(Source::from_page(self.web()?.load(address, false)?)),
            None => Ok(Source::from_folder(folder::open(location, options)?)),
        }
    }

    /// Loads a source again, or for the first time if it couldn't be before.
    fn load_again(&self, source: &Source, options: Options) -> Result<Source, LoadError> {
        match &source.content {
            Content::Folder(folder) => Ok(Source::from_folder(folder::refresh(folder, options)?)),
            Content::Web(page) => Ok(Source::from_page(self.web()?.load(&page.location, true)?)),
            Content::Nothing => self.load_source(source_path(source), options),
        }
    }

    /// Loads the open collection again, or only the folders in it. The item at
    /// `index` stays selected, or the one that took its place if it is gone.
    pub fn reload(&self, collection: &Collection, index: usize, only_folders: bool) -> Result<Collection, LoadError> {
        let folder = collection.folder().and_then(|folder| folder.location.to_str().ok());
        let options = self.scan_options(folder);
        let members = match collection.only() {
            // No site is asked for a page either.
            Some(source) if only_folders && is_address(source_path(source)) => collection.members.clone(),
            Some(source) => vec![self.load_again(source, options)?.into()],
            None => self.load_members(&collection.members, options, only_folders, true)?,
        };
        Ok(Collection::new(members, collection.mix).select_as(collection, index))
    }

    /// Loads the sources of a mix again, all at the same time. One that fails
    /// stays as it was, with its error. Fails if all of them do, or, unless
    /// `may_be_empty`, if none that didn't has any items.
    fn load_members(
        &self,
        members: &[Member],
        options: Options,
        only_folders: bool,
        may_be_empty: bool,
    ) -> Result<Vec<Member>, LoadError> {
        let load = |member: &Member| match only_folders && is_address(source_path(&member.source)) {
            true => member.clone(),
            false => match self.load_again(&member.source, options) {
                Ok(source) => source.into(),
                Err(error) => {
                    if let LoadError::Web(error) = &error {
                        eprintln!("Pixvitta: {error}");
                    }
                    Member { source: member.source.clone(), error: Some(error) }
                }
            },
        };
        let mut loaded: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = members.iter().map(|member| scope.spawn(|| load(member))).collect();
            threads.into_iter().map(|thread| thread.join().expect("loading doesn't panic")).collect()
        });
        if loaded.iter().any(|member: &Member| member.error.is_none() && (may_be_empty || member.source.count() > 0)) {
            return Ok(loaded);
        }
        let error = loaded.iter_mut().find_map(|member| member.error.take());
        Err(error.unwrap_or_else(|| web::Error::new(web::ErrorKind::NoMedia, "no source has any media").into()))
    }

    /// Loads one more source into the open collection, which makes it a mix.
    /// The item at `index` stays selected.
    pub fn add(&self, collection: &Collection, index: usize, location: &Path) -> Result<Collection, LoadError> {
        let known = if is_address(location) {
            CString::new(location.as_os_str().as_bytes().trim_ascii())
        } else {
            CString::new(folder::location(location)?.as_os_str().as_bytes())
        };
        if collection.is_member(&known.unwrap_or_default()) {
            return Err(LoadError::AlreadyThere);
        }
        let options = self.scan_options(None);
        let added = self.load_source(location, options)?;
        if collection.is_member(&added.location) {
            return Err(LoadError::AlreadyThere);
        }
        // A mix is in the app's order, which may not be the folder's.
        let reordered = collection.folder().filter(|folder| {
            let own = self.scan_options(folder.location.to_str().ok());
            (own.order, own.reverse) != (options.order, options.reverse)
        });
        let mut members = match reordered.map(|folder| folder::refresh(folder, options)) {
            Some(Ok(folder)) => vec![Source::from_folder(folder).into()],
            _ => collection.members.clone(),
        };
        members.push(added.into());
        let mix = collection.mix.unwrap_or_else(new_id);
        let mut mix = Collection::new(members, Some(mix)).select_as(collection, index);
        mix.added = Some(mix.members.len() - 1);
        mix.changed = true;
        Ok(mix)
    }

    /// Opens a mix that was saved. A source that can't be loaded is there with
    /// its error and no items.
    pub fn load_mix(&self, id: u64) -> Result<Collection, LoadError> {
        let sources = self.lock().recents.mix(id).map(|mix| mix.sources.clone());
        let sources = sources.ok_or(LoadError::Folder(OpenError::NotFound))?;
        let missing = |source: Recent| Member::from(Source::missing(source.location, source.title));
        let missing: Vec<_> = sources.into_iter().map(missing).collect();
        let mut members: Vec<Member> = Vec::new();
        for member in self.load_members(&missing, self.scan_options(None), false, false)? {
            // Two locations can turn out to be the same source.
            if !members.iter().any(|other| other.source.location == member.source.location) {
                members.push(member);
            }
        }
        let mut mix = Collection::new(members, Some(id));
        mix.changed = true;
        Ok(mix)
    }

    /// The web, started if it wasn't yet.
    fn web(&self) -> web::Result<Arc<Service>> {
        let mut service = lock(&self.web.service);
        if self.web.over.load(Ordering::SeqCst) {
            return Err(web::Error::halted());
        }
        if let Some(service) = &*service {
            return Ok(service.clone());
        }
        let places = self.web.cache.clone().zip(self.web.lock.clone());
        let (cache, lock) = places.ok_or_else(|| web::Error::unavailable("there is no folder for files from the web"))?;
        let (cache, lock, test_port) = match std::env::var_os(TEST_PORT) {
            Some(port) => {
                let port = port.to_str().and_then(|port| port.parse().ok());
                // Not the real web instead, which the run is not meant for.
                let port = port.ok_or_else(|| web::Error::unavailable(format!("{TEST_PORT} is not a port")))?;
                (cache.with_added_extension("test"), lock.with_added_extension("test"), Some(port))
            }
            None => (cache, lock, None),
        };
        let transport = move || Https::new(test_port);
        let started = Service::start(cache, lock, self.account.clone(), transport, self.web.limited.clone(), self.notice.clone())?;
        Ok(service.insert(Arc::new(started)).clone())
    }

    /// Whether a site refused a request for coming too soon. Nothing is
    /// sent any more until the app restarts.
    pub fn limited(&self) -> bool {
        self.web.limited.load(Ordering::SeqCst)
    }

    /// Ends every request, now and later. Loads that are waiting return. A
    /// download that is being written is waited for.
    pub fn halt(&self) {
        self.web.over.store(true, Ordering::SeqCst);
        if let Some(service) = &*lock(&self.web.service) {
            service.halt();
        }
        self.downloads.finish();
    }

    fn scan_options(&self, location: Option<&str>) -> Options {
        let settings = self.lock().settings_for(location);
        Options {
            order: settings.file_order,
            reverse: settings.reverse_file_order,
            include_hidden: settings.include_hidden,
        }
    }

    /// Makes a collection the open one: its folder's settings take effect. A
    /// source that was opened or added goes to the front of the recent ones,
    /// and a mix that changed is saved.
    pub fn show(&self, collection: &Collection) {
        let mut state = self.lock();
        let folder = collection.folder().and_then(|folder| folder.location.to_str().ok()).map(str::to_string);
        // A source without a view mode of its own keeps the one showing.
        state.settings.view_mode = state.settings_for(state.open.as_deref()).view_mode;
        state.open = folder;
        let recent = |member: &Member| {
            let Source { location, title, .. } = &*member.source;
            Recent::new(location.clone(), title.to_str().ok().filter(|_| location.to_str().is_ok_and(is_web_location)))
        };
        if let Some(added) = collection.added {
            state.changed |= state.recents.add(recent(&collection.members[added]));
        }
        // After the source that made it, so that it is the newer one.
        if let Some(mix) = collection.mix.filter(|_| collection.changed) {
            state.recents.save_mix(mix, collection.members.iter().map(recent).collect());
            state.changed = true;
        }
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
        let video_volume = if settings.video_volume.is_finite() { settings.video_volume } else { before.video_volume };
        let after = Settings { video_volume, ..settings }.limited();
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

    /// Reads the recent sources and mixes.
    pub fn recents<T>(&self, read: impl FnOnce(&Recents) -> T) -> T {
        read(&self.lock().recents)
    }

    /// Changes them.
    pub fn change_recents(&self, change: impl FnOnce(&mut Recents)) {
        let mut state = self.lock();
        change(&mut state.recents);
        state.changed = true;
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
        let recent = state.recents.stored();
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

impl Drop for Library {
    fn drop(&mut self) {
        self.downloads.end();
        // A collection that is still held keeps the web going.
        self.notice.set(None);
    }
}

fn source_path(source: &Source) -> &Path {
    Path::new(OsStr::from_bytes(source.location.as_bytes()))
}

fn is_address(location: &Path) -> bool {
    location.to_str().is_some_and(is_web_location)
}

/// A number no other has. Never 0.
pub fn new_id() -> u64 {
    RandomState::new().hash_one(0).max(1)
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
    use crate::recents::Entry;

    fn title(entry: &Entry) -> &str {
        match entry {
            Entry::Source(source) => source.title.to_str().unwrap(),
            Entry::Mix(mix) => mix.title.to_str().unwrap(),
        }
    }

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
            Library::open(Some(&self.0.join("config")), None, None, Some(&self.0.join("electron")))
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
            library.recents(|recents| recents.entries().iter().map(|entry| title(entry).to_string()).collect())
        };
        assert_eq!(recent(&library), ["one", "two"]);
        library.change_recents(|recents| recents.forget(0));
        assert_eq!(recent(&library), ["two"]);
    }

    #[test]
    fn a_damaged_file_loses_only_what_is_damaged() {
        let fixture = Fixture::new("damaged");
        let config = fixture.0.join("config");
        std::fs::create_dir_all(&config).unwrap();
        let text = r#"{"settings": {"layout": "sideways", "videoLoop": false, "videoVolume": 7, "interfaceZoom": -900}, "recent": [3, "/a", {"location": "https://nhentai.net/g/1/", "title": "One"}], "folders": 1}"#;
        std::fs::write(config.join(FILE_NAME), text).unwrap();
        let library = fixture.library();
        let expected = Settings { video_loop: false, interface_zoom: -15, ..Settings::default() };
        assert_eq!(library.settings(), expected);
        let recents: Vec<_> = library.recents(|recents| recents.entries().iter().map(|entry| title(entry).to_string()).collect());
        assert_eq!(recents, ["a", "One"]);
        std::fs::write(config.join(FILE_NAME), "{").unwrap();
        assert_eq!(fixture.library().settings(), Settings::default());
    }

    #[test]
    fn the_first_start_takes_over_what_the_electron_app_remembers() {
        let fixture = Fixture::new("electron");
        let electron = fixture.0.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        let write = |name: &str, contents: Value| std::fs::write(electron.join(name), contents.to_string()).unwrap();
        let (one, two) = (fixture.0.join("one"), fixture.0.join("two"));
        let folder = |path: &Path, title: &str| serde_json::json!({ "location": path, "title": title, "providerId": "local-folder", "kind": "folder", "openedMs": 1 });
        let page = serde_json::json!({ "location": "https://nhentai.net/g/1/", "title": "Page", "providerId": "nhentai", "kind": "web", "openedMs": 3 });
        write("settings.json", serde_json::json!({
            "videoAutoplay": true, "videoLoopByDefault": false, "videoVolume": 0.5, "videoMuted": true,
            "fileOrder": "last-opened", "reverseFileOrder": true, "wrapNavigation": false, "includeHidden": true,
            "showVideoControls": false, "unobtrusiveViewerControls": true, "mediaScaleMode": "fit-window",
            "viewerLayout": "immersive", "glowEffects": true
        }));
        write("recent-sources.json", serde_json::json!([
            { "kind": "mix", "id": "0b9f", "name": "Both", "pinned": true, "members": [folder(&one, "one"), page.clone()], "openedMs": 2 },
            page, 3, folder(&two, ""), folder(&two, "two"),
            { "kind": "mix", "id": "77aa", "pinned": false, "members": [folder(&two, "two"), folder(&one, "one")], "openedMs": 0 },
        ]));
        write("folder-settings.json", serde_json::json!({
            (one.to_str().unwrap()): { "fileOrder": "size", "viewerLayout": "classic", "mediaScaleMode": "native-or-smaller", "viewMode": "continuous" },
            "/damaged": 1,
            "/changed last": { "viewMode": "single" }
        }));

        let library = fixture.library();
        let expected = Settings {
            file_order: Order::LastOpened,
            reverse_file_order: true,
            include_hidden: true,
            wrap_navigation: false,
            layout: Layout::Immersive,
            media_size: MediaSize::FitWindow,
            view_mode: ViewMode::Single,
            auto_hide_controls: true,
            glow_effects: true,
            video_controls: false,
            video_autoplay: true,
            video_loop: false,
            video_muted: true,
            video_volume: 0.5,
            interface_zoom: 0,
        };
        assert_eq!(library.settings(), expected);
        let recents = |library: &Library| -> Vec<(String, bool)> {
            let recent = |entry: &Entry| (title(entry).to_string(), matches!(entry, Entry::Mix(mix) if mix.pinned()));
            library.recents(|recents| recents.entries().iter().map(recent).collect())
        };
        let listed = [("Both", true), ("Page", false), ("two", false), ("two + one", false)];
        let listed = listed.map(|(title, pinned)| (title.to_string(), pinned));
        assert_eq!(recents(&library), listed);
        // Oldest first, as the oldest goes when there are too many.
        let folders: Vec<_> = library.lock().folders.iter().map(|folder| folder.location.clone()).collect();
        assert_eq!(folders, [one.to_str().unwrap(), "/changed last"]);
        // Quitting without a change leaves the next start to do it again.
        library.save().unwrap();
        assert!(!fixture.0.join("config").join(FILE_NAME).exists());
        library.change_recents(|_| {});
        library.save().unwrap();

        // From then on the library is the app's own.
        write("settings.json", serde_json::json!({}));
        write("recent-sources.json", serde_json::json!([]));
        let library = fixture.library();
        assert_eq!((library.settings(), recents(&library)), (expected, listed.to_vec()));
        fixture.show(&library, "one");
        let settings = library.settings();
        assert_eq!((settings.file_order, settings.reverse_file_order), (Order::Size, true));
        assert_eq!((settings.layout, settings.media_size), (Layout::Classic, MediaSize::NativeOrSmaller));
        assert_eq!(settings.view_mode, ViewMode::Continuous);
    }

    #[test]
    fn old_or_damaged_files_of_the_electron_app_give_what_they_can() {
        let fixture = Fixture::new("electron-damaged");
        let electron = fixture.0.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::write(electron.join("recent-sources.json"), "[{").unwrap();
        let text = r#"{"fileOrder": "modified-newest", "videoScaleMode": "fit-window", "interfaceZoom": 12, "viewerLayout": "sideways", "videoMuted": true}"#;
        std::fs::write(electron.join("settings.json"), text).unwrap();
        let expected =
            Settings { file_order: Order::Modified, media_size: MediaSize::FitWindow, video_muted: true, ..Settings::default() };
        assert_eq!(fixture.library().settings(), expected);
        // A name cut inside an emoji, next to whole ones and what only looks
        // like an escape.
        let text = r#"[{"kind": "mix", "id": "a", "name": "\ud83d\ude00 \\ud83d \ud83d", "pinned": true,
            "members": [{"location": "/a", "title": "a"}, {"location": "/b", "title": "b"}]}, {"location": "/c", "title": "c"}]"#;
        std::fs::write(electron.join("recent-sources.json"), text).unwrap();
        let recents = |recents: &Recents| recents.entries().iter().map(|entry| title(entry).to_string()).collect::<Vec<_>>();
        assert_eq!(fixture.library().recents(recents), ["😀 \\ud83d", "c"]);
        // A library that is there but can't be read isn't a first start.
        std::fs::create_dir_all(fixture.0.join("config")).unwrap();
        std::fs::write(fixture.0.join("config").join(FILE_NAME), "{").unwrap();
        assert_eq!(fixture.library().settings(), Settings::default());
    }

    /// A fixture whose folders have files named after them, "one-1" and so on.
    fn with_files(name: &str, files: &[(&str, usize)]) -> Fixture {
        let fixture = Fixture::new(name);
        for (folder, count) in files {
            for number in 1..=*count {
                std::fs::write(fixture.0.join(folder).join(format!("{folder}-{number}.jpg")), "x").unwrap();
            }
        }
        fixture
    }

    fn names(collection: &Collection) -> Vec<String> {
        let name = |index| collection.name(index).unwrap().to_str().unwrap().replace(".jpg", "");
        (0..collection.count()).map(name).collect()
    }

    #[test]
    fn a_reload_keeps_the_selected_file() {
        let fixture = with_files("reload", &[("one", 3)]);
        let library = fixture.library();
        let folder = library.load(&fixture.0.join("one")).unwrap();
        // It has changed, and there is one before it.
        std::fs::write(fixture.0.join("one/one-2.jpg"), "changed").unwrap();
        std::fs::write(fixture.0.join("one/a.jpg"), "x").unwrap();
        let folder = library.reload(&folder, 1, false).unwrap();
        assert_eq!((names(&folder)[folder.selected].as_str(), folder.selected), ("one-2", 2));
        // The next file takes the place of one that is gone.
        std::fs::remove_file(fixture.0.join("one/one-2.jpg")).unwrap();
        let folder = library.reload(&folder, 2, false).unwrap();
        assert_eq!(names(&folder)[folder.selected], "one-3");
        std::fs::remove_file(fixture.0.join("one/one-3.jpg")).unwrap();
        let folder = library.reload(&folder, 2, false).unwrap();
        assert_eq!(names(&folder)[folder.selected], "one-1");
    }

    #[test]
    fn hidden_files_stay_after_opening_one_until_the_setting_hides_them() {
        let fixture = with_files("hidden", &[("one", 2), ("two", 1)]);
        for name in [".a", ".b"] {
            std::fs::write(fixture.0.join(format!("one/{name}.jpg")), "x").unwrap();
        }
        let library = fixture.library();
        let shown = |collection: &Collection| names(collection)[collection.selected].clone();
        let include_hidden = |include_hidden| library.change_settings(Settings { include_hidden, ..library.settings() });

        let opened = library.load(&fixture.0.join("one/.b.jpg")).unwrap();
        library.show(&opened);
        library.change_settings(Settings { reverse_file_order: true, ..library.settings() });
        let folder = library.reload(&opened, opened.selected, true).unwrap();
        assert_eq!((names(&folder), shown(&folder)), (["one-2", "one-1", ".b", ".a"].map(String::from).to_vec(), ".b".into()));
        // Every reload after that keeps them too.
        let folder = library.reload(&folder, folder.selected, false).unwrap();
        assert_eq!((folder.count(), shown(&folder)), (4, ".b".into()));

        // In a mix as well, also when making it puts the folder in another
        // order. The other sources keep to the setting.
        std::fs::write(fixture.0.join("two/.c.jpg"), "x").unwrap();
        library.show(&library.load(&fixture.0.join("two")).unwrap());
        library.change_settings(Settings { reverse_file_order: false, ..library.settings() });
        let mix = library.add(&folder, folder.selected, &fixture.0.join("two")).unwrap();
        library.show(&mix);
        let expected = [".a", "two-1", ".b", "one-1", "one-2"].map(String::from).to_vec();
        assert_eq!((names(&mix), shown(&mix)), (expected.clone(), ".b".into()));
        let mix = library.reload(&mix, mix.selected, false).unwrap();
        assert_eq!((names(&mix), shown(&mix)), (expected, ".b".into()));

        // Turning the setting on and off hides them, and the one on screen
        // makes way for the file that takes its place.
        for (collection, left, next) in [(folder, vec!["one-2", "one-1"], "one-1"), (mix, vec!["one-1", "two-1", "one-2"], "one-2")] {
            library.show(&collection);
            include_hidden(true);
            let all = library.reload(&collection, collection.selected, true).unwrap();
            include_hidden(false);
            let rest = library.reload(&all, all.selected, true).unwrap();
            assert_eq!((shown(&all), names(&rest), shown(&rest)), (".b".into(), left.into_iter().map(String::from).collect(), next.into()));
        }
    }

    #[test]
    fn hiding_the_only_files_of_a_mix_leaves_it_empty() {
        let fixture = Fixture::new("only-hidden");
        for folder in ["one", "two"] {
            std::fs::write(fixture.0.join(folder).join(".a.jpg"), "x").unwrap();
        }
        let library = fixture.library();
        let include_hidden = |include_hidden| library.change_settings(Settings { include_hidden, ..library.settings() });
        include_hidden(true);
        let one = library.load(&fixture.0.join("one")).unwrap();
        let mix = library.add(&one, 0, &fixture.0.join("two")).unwrap();
        assert_eq!((one.count(), mix.count()), (1, 2));
        include_hidden(false);
        // As a folder by itself.
        assert_eq!(library.reload(&one, 0, true).unwrap().count(), 0);
        let empty = library.reload(&mix, 0, true).unwrap();
        assert_eq!((empty.count(), empty.members.len()), (0, 2));
        include_hidden(true);
        assert_eq!(library.reload(&empty, 0, true).unwrap().count(), 2);
        // Also when the other folder is gone, which keeps what it had.
        std::fs::remove_dir_all(fixture.0.join("two")).unwrap();
        include_hidden(false);
        let mix = library.reload(&mix, 0, true).unwrap();
        assert_eq!((mix.count(), mix.members[1].error.is_some()), (1, true));
    }

    #[test]
    fn a_mix_is_saved_as_it_is_built_and_opens_again() {
        let fixture = with_files("mix", &[("one", 2), ("two", 2)]);
        let library = fixture.library();
        let titles = |library: &Library| -> Vec<String> {
            library.recents(|recents| recents.entries().iter().map(|entry| title(entry).to_string()).collect())
        };
        fixture.show(&library, "one");
        library.change_settings(Settings { reverse_file_order: true, ..library.settings() });
        let one = library.load(&fixture.0.join("one")).unwrap();
        // The app's order is another by the time the mix is made.
        fixture.show(&library, "two");
        library.change_settings(Settings { reverse_file_order: false, ..library.settings() });
        library.show(&one);
        assert_eq!(names(&one), ["one-2", "one-1"]);

        assert!(matches!(library.add(&one, 0, &fixture.0.join("one/one-1.jpg")), Err(LoadError::AlreadyThere)));
        let mix = library.add(&one, 0, &fixture.0.join("two")).unwrap();
        library.show(&mix);
        assert_eq!((names(&mix), mix.selected), (["one-1", "two-1", "one-2", "two-2"].map(String::from).to_vec(), 2));
        assert_eq!(titles(&library), ["one + two", "two", "one"]);
        assert!(!library.settings().reverse_file_order);
        library.save().unwrap();

        let library = fixture.library();
        std::fs::remove_dir_all(fixture.0.join("one")).unwrap();
        let mix = library.load_mix(mix.mix.unwrap()).unwrap();
        library.show(&mix);
        assert_eq!(names(&mix), ["two-1", "two-2"]);
        assert_eq!((mix.members[0].source.title.as_c_str(), mix.members[0].error.is_some()), (c"one", true));
        // It is tried again, and has its items once it works.
        std::fs::create_dir_all(fixture.0.join("one")).unwrap();
        std::fs::write(fixture.0.join("one/back.jpg"), "x").unwrap();
        let mix = library.reload(&mix, 1, false).unwrap();
        assert_eq!((names(&mix), mix.selected), (["back", "two-1", "two-2"].map(String::from).to_vec(), 2));
        // One that goes missing keeps its items, unless they all do.
        std::fs::remove_dir_all(fixture.0.join("one")).unwrap();
        let mix = library.reload(&mix, 0, true).unwrap();
        assert_eq!((mix.count(), mix.members[0].error.is_some()), (3, true));
        std::fs::remove_dir_all(fixture.0.join("two")).unwrap();
        assert!(library.reload(&mix, 0, false).is_err());

        // A page is not a folder, also when it is the only source.
        let page = Collection::alone(Source::missing(c"https://nhentai.net/g/1/".into(), c"".into()));
        assert!(library.reload(&page, 0, false).is_err());
        assert!(library.reload(&page, 0, true).is_ok());

        library.show(&mix.without(0, 0));
        assert_eq!(titles(&library), ["two", "one"]);
    }

    #[test]
    fn a_folder_is_known_by_its_exact_name() {
        let fixture = with_files("exact-name", &[("one", 1)]);
        // The same but for a space at the end.
        std::fs::create_dir_all(fixture.0.join("one ")).unwrap();
        std::fs::write(fixture.0.join("one /other.jpg"), "x").unwrap();
        let library = fixture.library();
        let one = library.load(&fixture.0.join("one")).unwrap();
        let mix = library.add(&one, 0, &fixture.0.join("one ")).unwrap();
        assert_eq!(names(&mix), ["one-1", "other"]);
        assert!(matches!(library.add(&mix, 0, &fixture.0.join("one ")), Err(LoadError::AlreadyThere)));
        // Spaces around an address don't count.
        let page = Collection::alone(Source::missing(c"https://nhentai.net/g/1/".into(), c"".into()));
        assert!(matches!(library.add(&page, 0, Path::new(" https://nhentai.net/g/1/ ")), Err(LoadError::AlreadyThere)));
    }
}
