//! Folder source: the top level of one directory, in the order asked for.
//! Same rules as the Electron app's scanner: hidden files are skipped unless
//! asked for, and symlinks are followed to regular files.
//!
//! A file whose extension is in the image or video list is listed as that
//! kind without being opened. Every other file, with no extension or an
//! unrecognised one, is opened and its first bytes (one read of at most
//! `sniff::HEAD_BYTES`) say whether it is an image or a video
//! (`sniff::listed_kind`). Reading every file's header would cost a seek per
//! file on a hard disk or network share, tens of seconds for a large folder,
//! and nearly every media file has the right extension. The decoder goes by
//! content either way, so a JPEG named `.png` still opens.
//!
//! For files listed by extension, `Entry::kind` checks the header on first
//! use. An unambiguous signature overrides the extension, so an MP4 named
//! `.gif` plays as a video. HEIF sequences keep the kind from the extension.

use crate::sniff::{self, Format, Kind};
use icu_collator::options::{CollatorOptions, Strength};
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale_core::Locale;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::ffi::{CString, OsStr};
use std::fs::{File, Metadata};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// Matches `pv_file_order` in pixvitta.h. The dates put the newest first and
/// the size the largest; names break ties.
#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    #[default]
    Name = 0,
    Kind = 1,
    LastOpened = 2,
    DateAdded = 3,
    Modified = 4,
    Created = 5,
    Size = 6,
    Random = 7,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub order: Order,
    pub reverse: bool,
    pub include_hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    NotFound,
    Io,
    /// A file that is not an image or a video.
    Unsupported,
}

impl From<std::io::Error> for OpenError {
    fn from(error: std::io::Error) -> OpenError {
        match error.kind() {
            std::io::ErrorKind::NotFound => OpenError::NotFound,
            _ => OpenError::Io,
        }
    }
}

/// A folder as it was when it was read.
pub struct Folder {
    /// The folder's absolute path.
    pub location: CString,
    pub entries: Vec<Entry>,
    /// The entry to show first.
    pub selected: usize,
    order: Order,
    /// Decides a random order.
    seed: u64,
    /// It has its hidden files although the options leave them out, as it was
    /// opened with one of them.
    reveals_hidden: bool,
}

pub struct Entry {
    /// NUL-terminated path bytes, handed to C as they are.
    pub path: CString,
    /// Changes when the file's content does, as far as its size and
    /// modification time tell.
    pub stamp: u64,
    /// What the scan listed the file as.
    listed: Kind,
    /// What the file is, once its content has been read.
    checked: OnceLock<Kind>,
}

impl Entry {
    /// What the scan listed the file as. Never touches the disk.
    pub fn listed(&self) -> Kind {
        self.checked.get().copied().unwrap_or(self.listed)
    }

    /// What the file is. For a file listed by its extension, the first call
    /// reads its first bytes; later calls don't touch the disk.
    pub fn kind(&self) -> Kind {
        *self.checked.get_or_init(|| {
            let path = Path::new(OsStr::from_bytes(self.path.as_bytes()));
            match head(path).as_deref().and_then(sniff::format) {
                // A sequence can be opened either way: as a video for video
                // extensions, and as an animated image otherwise.
                Some(Format::HeifSequence) | None => self.listed,
                Some(format) => format.kind(),
            }
        })
    }
}

// The usual extensions of what the core opens: every format `image.rs`
// decodes, and the video containers the plan lists.
const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "ico", "avif", "heic", "heif", "hif", "jxl", "svg", "svgz"];
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "webm", "ogv", "ogg", "mkv", "avi"];

fn kind_by_extension(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        Some(Kind::Image)
    } else if VIDEO_EXTENSIONS.contains(&extension.as_str()) {
        Some(Kind::Video)
    } else {
        None
    }
}

fn head(path: &Path) -> Option<Vec<u8>> {
    sniff::head(&mut File::open(path).ok()?).ok()
}

/// What a scan lists a regular file as, and what it is if that took reading
/// it. None for one that isn't media.
fn listing(path: &Path) -> Option<(Kind, OnceLock<Kind>)> {
    if let Some(kind) = kind_by_extension(path) {
        return Some((kind, OnceLock::new()));
    }
    let kind = sniff::listed_kind(&head(path)?)?;
    Some((kind, OnceLock::from(kind)))
}

/// Opens a folder, or the folder a file is in with that file selected.
pub fn open(path: &Path, options: Options) -> Result<Folder, OpenError> {
    let path = absolute(path)?;
    let metadata = path.metadata()?;
    if metadata.is_dir() {
        return read(&path, options, new_seed(), false);
    }
    // Before its folder is read, which would be once for each of many.
    if !metadata.is_file() || listing(&path).is_none() {
        return Err(OpenError::Unsupported);
    }
    let hidden = path.file_name().is_some_and(is_hidden);
    let mut folder = read(path.parent().ok_or(OpenError::Unsupported)?, options, new_seed(), hidden)?;
    folder.selected = folder.find(&path).ok_or(OpenError::Unsupported)?;
    Ok(folder)
}

/// The folder that `open` would read for this path.
pub fn location(path: &Path) -> Result<PathBuf, OpenError> {
    let path = absolute(path)?;
    match path.parent() {
        Some(parent) if !path.metadata()?.is_dir() => Ok(parent.to_path_buf()),
        _ => Ok(path),
    }
}

/// Reads the folder again. A random order stays as it was, and so do the
/// hidden files that opening one of them let in. Once the options include
/// hidden files themselves, a later refresh without them leaves them out.
pub fn refresh(folder: &Folder, options: Options) -> Result<Folder, OpenError> {
    let location = Path::new(OsStr::from_bytes(folder.location.as_bytes()));
    let seed = if folder.order == Order::Random { folder.seed } else { new_seed() };
    read(location, options, seed, folder.reveals_hidden)
}

impl Folder {
    /// Where a file is listed. On a disk that ignores letter case, its entry
    /// can have another name than the path, and is found as the same file.
    fn find(&self, path: &Path) -> Option<usize> {
        let mut entries = self.entries.iter().map(|entry| Path::new(OsStr::from_bytes(entry.path.as_bytes())));
        // Of a symlink itself, as what it links to can be listed too.
        let identity = |path: &Path| path.symlink_metadata().ok().map(|metadata| (metadata.dev(), metadata.ino()));
        entries.clone().position(|entry| entry == path).or_else(|| {
            let file = identity(path)?;
            entries.position(|entry| identity(entry) == Some(file))
        })
    }
}

/// The absolute path without `.`, `..` or a trailing slash. Symlinks stay as
/// they were given, so a folder keeps the name the user knows it by.
fn absolute(path: &Path) -> Result<PathBuf, OpenError> {
    let mut result = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        match part {
            Component::ParentDir => {
                result.pop();
            }
            part => result.push(part),
        }
    }
    Ok(result)
}

fn new_seed() -> u64 {
    // Each RandomState has its own random keys.
    std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0)
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}

struct Found {
    name: String,
    metadata: Metadata,
    entry: Entry,
}

/// `reveal` lets hidden files in whatever the options say.
fn read(location: &Path, options: Options, seed: u64, reveal: bool) -> Result<Folder, OpenError> {
    let mut found: Vec<Found> = std::fs::read_dir(location)?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name();
            if !options.include_hidden && !reveal && is_hidden(&name) {
                return None;
            }
            let path = location.join(&name);
            // fs::metadata follows symlinks; broken links and links to
            // directories drop out here.
            let metadata = std::fs::metadata(&path).ok().filter(Metadata::is_file)?;
            let (listed, checked) = listing(&path)?;
            let path = CString::new(path.as_os_str().as_bytes()).ok()?;
            let stamp = hash((metadata.len(), metadata.mtime(), metadata.mtime_nsec()));
            Some(Found {
                name: name.to_string_lossy().into_owned(),
                metadata,
                entry: Entry { path, stamp, listed, checked },
            })
        })
        .collect();
    sort(&mut found, options.order, seed);
    if options.reverse {
        found.reverse();
    }
    Ok(Folder {
        location: CString::new(location.as_os_str().as_bytes()).map_err(|_| OpenError::NotFound)?,
        entries: found.into_iter().map(|found| found.entry).collect(),
        selected: 0,
        order: options.order,
        seed,
        reveals_hidden: reveal && !options.include_hidden,
    })
}

fn sort(found: &mut [Found], order: Order, seed: u64) {
    let names = name_order();
    found.sort_by(|a, b| names.compare(&a.name, &b.name).then_with(|| a.name.cmp(&b.name)));
    // The sorts below are stable, so names break ties.
    match order {
        Order::Name => {}
        Order::Kind => found.sort_by(|a, b| {
            let extension = |found: &Found| {
                let extension = Path::new(&found.name).extension().unwrap_or_default();
                extension.to_string_lossy().to_lowercase()
            };
            (a.entry.listed as i32, extension(a)).cmp(&(b.entry.listed as i32, extension(b)))
        }),
        Order::LastOpened => found.sort_by_key(|file| Reverse(file.metadata.accessed().ok())),
        // When the file appeared in this folder, or last changed in any way.
        Order::DateAdded => found.sort_by_key(|file| Reverse((file.metadata.ctime(), file.metadata.ctime_nsec()))),
        Order::Modified => found.sort_by_key(|file| Reverse(file.metadata.modified().ok())),
        Order::Created => found.sort_by_key(|file| Reverse(file.metadata.created().ok())),
        Order::Size => found.sort_by_key(|file| Reverse(file.metadata.len())),
        Order::Random => found.sort_by_cached_key(|file| hash((seed, &file.name))),
    }
}

/// Orders names as the user's language does. Upper and lower case and accents
/// don't count, and numbers are in the order of their value, so "2.jpg" sorts
/// before "10.jpg". The Electron app's Intl.Collator does the same.
fn name_order() -> &'static CollatorBorrowed<'static> {
    static ORDER: OnceLock<CollatorBorrowed<'static>> = OnceLock::new();
    ORDER.get_or_init(|| name_order_in(&language()))
}

/// Such as "pt-BR". It is the locale's, as in the Electron app: `sys_locale`
/// would prefer LANGUAGE, which is about translations.
#[cfg(target_os = "linux")]
fn language() -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    // Without what follows it in "pt_BR.UTF-8" or "ca_ES@valencia".
    locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-")
}

#[cfg(not(target_os = "linux"))]
fn language() -> String {
    sys_locale::get_locale().unwrap_or_default()
}

/// For a language such as "pt-BR"; for one that is unknown, an order that suits
/// most.
fn name_order_in(language: &str) -> CollatorBorrowed<'static> {
    let mut preferences = CollatorPreferences::from(Locale::try_from_str(language).unwrap_or(Locale::UNKNOWN));
    preferences.numeric_ordering = Some(CollationNumericOrdering::True);
    let mut options = CollatorOptions::default();
    options.strength = Some(Strength::Primary);
    Collator::try_new(preferences, options).expect("the data is built in")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// A folder of files, each `(name, bytes, age in days)`, removed when
    /// dropped.
    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str, files: &[(&str, usize, u64)]) -> Fixture {
            let path = std::env::temp_dir().join(format!("pixvitta-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            let fixture = Fixture(path);
            for (name, bytes, age) in files {
                fixture.write(name, *bytes, *age);
            }
            fixture
        }

        fn write(&self, name: &str, bytes: usize, age: u64) {
            let path = self.0.join(name);
            std::fs::write(&path, vec![0; bytes]).unwrap();
            let modified = SystemTime::now() - Duration::from_secs(age * 86400);
            File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
        }

        fn open(&self, options: Options) -> Folder {
            open(&self.0, options).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(folder: &Folder) -> Vec<String> {
        let name = |entry: &Entry| Path::new(OsStr::from_bytes(entry.path.as_bytes())).file_name().unwrap().to_owned();
        folder.entries.iter().map(|entry| name(entry).into_string().unwrap()).collect()
    }

    fn by(order: Order) -> Options {
        Options { order, ..Options::default() }
    }

    const FILES: &[(&str, usize, u64)] =
        &[("10.jpg", 5, 1), ("2.JPG", 30, 3), ("b.mp4", 20, 2), ("a.png", 5, 4), (".hidden.jpg", 1, 0), ("notes.txt", 9, 0)];

    #[test]
    fn names_are_in_the_order_of_the_language() {
        let sorted = |language: &str, names: &[&'static str]| {
            let order = name_order_in(language);
            let mut names = names.to_vec();
            names.sort_by(|a, b| order.compare(a, b));
            names
        };
        assert_eq!(sorted("de-DE", &["Zebra", "öl", "orange", "Ofen"]), ["Ofen", "öl", "orange", "Zebra"]);
        assert_eq!(sorted("sv-SE", &["Zebra", "öl", "orange", "Ofen"]), ["Ofen", "orange", "Zebra", "öl"]);
        assert_eq!(sorted("pt-BR", &["foto 10", "Foto 9", "água", "ameixa", "Abacate"]), ["Abacate", "água", "ameixa", "Foto 9", "foto 10"]);
        assert_eq!(sorted("no such language", &["b", "Á", "10", "9"]), ["9", "10", "Á", "b"]);
    }

    #[test]
    fn orders_files() {
        let fixture = Fixture::new("orders", FILES);
        assert_eq!(names(&fixture.open(by(Order::Name))), ["2.JPG", "10.jpg", "a.png", "b.mp4"]);
        assert_eq!(names(&fixture.open(by(Order::Kind))), ["2.JPG", "10.jpg", "a.png", "b.mp4"]);
        assert_eq!(names(&fixture.open(by(Order::Modified))), ["10.jpg", "b.mp4", "2.JPG", "a.png"]);
        assert_eq!(names(&fixture.open(by(Order::Size))), ["2.JPG", "b.mp4", "10.jpg", "a.png"]);
        let reversed = Options { reverse: true, include_hidden: true, ..by(Order::Name) };
        assert_eq!(names(&fixture.open(reversed)), ["b.mp4", "a.png", "10.jpg", "2.JPG", ".hidden.jpg"]);
    }

    #[test]
    fn a_random_order_stays_through_a_refresh() {
        let files: Vec<(String, usize, u64)> = (0..50).map(|n| (format!("{n}.jpg"), 1, 0)).collect();
        let files: Vec<_> = files.iter().map(|(name, bytes, age)| (name.as_str(), *bytes, *age)).collect();
        let fixture = Fixture::new("random", &files);
        let first = fixture.open(by(Order::Random));
        assert_ne!(names(&first), names(&fixture.open(by(Order::Random))));
        assert_eq!(names(&first), names(&refresh(&first, by(Order::Random)).unwrap()));
    }

    #[test]
    fn a_stamp_changes_with_the_file() {
        let fixture = Fixture::new("stamp", FILES);
        let before = fixture.open(by(Order::Name));
        fixture.write("2.JPG", 31, 3);
        let after = fixture.open(by(Order::Name));
        assert_ne!(before.entries[0].stamp, after.entries[0].stamp);
        assert_eq!(before.entries[1].stamp, after.entries[1].stamp);
    }

    #[test]
    fn a_file_opens_its_folder_there() {
        let fixture = Fixture::new("file", FILES);
        let folder = open(&fixture.0.join("../").join(fixture.0.file_name().unwrap()).join("a.png"), by(Order::Name)).unwrap();
        assert_eq!(folder.location.as_bytes(), fixture.0.as_os_str().as_bytes());
        assert_eq!(names(&folder)[folder.selected], "a.png");
        // A hidden file shows itself and the other hidden files.
        let folder = open(&fixture.0.join(".hidden.jpg"), by(Order::Name)).unwrap();
        assert_eq!(names(&folder)[folder.selected], ".hidden.jpg");
        assert_eq!(open(&fixture.0.join("notes.txt"), by(Order::Name)).err(), Some(OpenError::Unsupported));
        assert_eq!(open(&fixture.0.join("gone"), by(Order::Name)).err(), Some(OpenError::NotFound));
    }

    #[test]
    fn a_file_is_found_under_the_name_it_is_listed_with() {
        let fixture = Fixture::new("names", FILES);
        // Links to it, before it in the list and after.
        for link in ["1.png", "z.png"] {
            std::os::unix::fs::symlink("a.png", fixture.0.join(link)).unwrap();
        }
        let folder = fixture.open(by(Order::Name));
        // Stands in for "A.PNG" on a disk that ignores letter case.
        let elsewhere = Fixture::new("other-names", &[]);
        let other_name = elsewhere.0.join("A.PNG");
        std::fs::hard_link(fixture.0.join("a.png"), &other_name).unwrap();
        assert_eq!(names(&folder)[folder.find(&other_name).unwrap()], "a.png");
        assert_eq!(folder.find(&fixture.0.join("notes.txt")), None);
    }
}
