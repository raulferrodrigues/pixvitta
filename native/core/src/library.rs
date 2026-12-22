//! What the app remembers between runs: the settings, what each folder
//! overrides, and the recent folders. One JSON file in the app's
//! configuration folder.
//!
//! A change to a setting saves to the app's settings. The settings that
//! depend on what is in a folder (`FolderSettings`) are also remembered by
//! the open folder, so the app's own are the default for folders that never
//! changed them.

use crate::collection::Collection;
use crate::folder::{self, OpenError, Options, Order};
use crate::view::MediaSize;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ffi::CString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const FILE_NAME: &str = "library.json";
const MAX_RECENT: usize = 10;
const MAX_FOLDERS: usize = 1000;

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

#[derive(Default)]
struct State {
    settings: Settings,
    /// In the order they last changed, oldest first.
    folders: Vec<RememberedFolder>,
    /// Newest first.
    recent: Vec<CString>,
    /// The open folder. Folders whose path isn't UTF-8 are not remembered.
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
}

impl Library {
    /// `directory` holds the app's configuration and need not exist. A
    /// missing or unreadable file, or a part of it, means the defaults.
    pub fn open(directory: Option<&Path>) -> Library {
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
        let recent = list("recent").into_iter().filter_map(|path| CString::new(path.as_str()?).ok());
        let state = State {
            settings,
            folders: folders.collect(),
            recent: recent.take(MAX_RECENT).collect(),
            ..State::default()
        };
        Library { file, state: Mutex::new(state) }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Loads a folder, or the folder a file is in, in the order it
    /// remembers. Changes nothing here; pass the result to `show`.
    pub fn load(&self, path: &Path) -> Result<Collection, OpenError> {
        let location = folder::location(path)?;
        folder::open(path, self.scan_options(location.to_str())).map(Collection::from_folder)
    }

    /// Loads the open collection again, as `folder::refresh` does.
    pub fn reload(&self, collection: &Collection, index: usize) -> Result<Collection, OpenError> {
        let folder = &collection.folder;
        let options = self.scan_options(folder.location.to_str().ok());
        folder::refresh(folder, index, options).map(Collection::from_folder)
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
    /// it goes to the front of the recent folders unless it was already open.
    pub fn show(&self, collection: &Collection) {
        let folder = &collection.folder;
        let mut state = self.lock();
        let location = folder.location.to_str().ok().map(str::to_string);
        if location.is_some() && location == state.open {
            return;
        }
        // A folder without its own view mode keeps the one showing.
        state.settings.view_mode = state.settings_for(state.open.as_deref()).view_mode;
        if location.is_some() {
            state.recent.retain(|recent| *recent != folder.location);
            state.recent.insert(0, folder.location.clone());
            state.recent.truncate(MAX_RECENT);
            state.changed = true;
        }
        state.open = location;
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

    /// The bytes stay where they are until the list changes, though the
    /// vector around them may move.
    pub fn recent(&self, index: usize) -> *const std::ffi::c_char {
        self.lock().recent.get(index).map_or(std::ptr::null(), |path| path.as_ptr())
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
        let recent: Vec<_> = state.recent.iter().filter_map(|path| path.to_str().ok()).collect();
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
            Library::open(Some(&self.0.join("config")))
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
            library.lock().recent.iter().map(|path| path.to_str().unwrap().rsplit('/').next().unwrap().to_string()).collect()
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
        let text = r#"{"settings": {"layout": "sideways", "videoLoop": false, "videoVolume": 7}, "recent": [3, "/a"], "folders": 1}"#;
        std::fs::write(config.join(FILE_NAME), text).unwrap();
        let library = fixture.library();
        let expected = Settings { video_loop: false, ..Settings::default() };
        assert_eq!(library.settings(), expected);
        assert_eq!(library.recent_count(), 1);
        std::fs::write(config.join(FILE_NAME), "{").unwrap();
        assert_eq!(fixture.library().settings(), Settings::default());
    }
}
