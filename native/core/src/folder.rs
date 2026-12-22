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
use serde::{Deserialize, Serialize};
use std::cmp::{Ordering, Reverse};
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
                // A sequence can be opened either way. Keep playing its
                // track for video extensions and showing its still otherwise.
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

/// Opens a folder, or the folder a file is in with that file selected.
pub fn open(path: &Path, options: Options) -> Result<Folder, OpenError> {
    let path = absolute(path)?;
    if path.metadata()?.is_dir() {
        return read(&path, options, new_seed());
    }
    let hidden = path.file_name().is_some_and(is_hidden);
    let options = Options { include_hidden: options.include_hidden || hidden, ..options };
    let mut folder = read(path.parent().ok_or(OpenError::Unsupported)?, options, new_seed())?;
    folder.selected = folder.find(path.as_os_str().as_bytes()).ok_or(OpenError::Unsupported)?;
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

/// Reads the folder again, keeping the entry at `index` selected, or the one
/// that took its place if its file is gone. A random order stays as it was.
pub fn refresh(folder: &Folder, index: usize, options: Options) -> Result<Folder, OpenError> {
    let location = Path::new(OsStr::from_bytes(folder.location.as_bytes()));
    let seed = if folder.order == Order::Random { folder.seed } else { new_seed() };
    let mut fresh = read(location, options, seed)?;
    let same = folder.entries.get(index).and_then(|entry| fresh.find(entry.path.as_bytes()));
    fresh.selected = same.unwrap_or(index.min(fresh.entries.len().saturating_sub(1)));
    Ok(fresh)
}

impl Folder {
    fn find(&self, path: &[u8]) -> Option<usize> {
        self.entries.iter().position(|entry| entry.path.as_bytes() == path)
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

fn read(location: &Path, options: Options, seed: u64) -> Result<Folder, OpenError> {
    let mut found: Vec<Found> = std::fs::read_dir(location)?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name();
            if !options.include_hidden && is_hidden(&name) {
                return None;
            }
            let path = location.join(&name);
            let by_extension = kind_by_extension(&path);
            // fs::metadata follows symlinks; broken links and links to
            // directories drop out here.
            let metadata = std::fs::metadata(&path).ok().filter(Metadata::is_file)?;
            let (listed, checked) = match by_extension {
                Some(kind) => (kind, OnceLock::new()),
                None => {
                    let kind = sniff::listed_kind(&head(&path)?)?;
                    (kind, OnceLock::from(kind))
                }
            };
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
    })
}

fn sort(found: &mut [Found], order: Order, seed: u64) {
    found.sort_by(|a, b| natural_cmp(&a.name, &b.name));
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

/// Case-insensitive natural order, like Intl.Collator with numeric: true, so
/// "2.jpg" sorts before "10.jpg".
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut x_digits = String::new();
                while let Some(digit) = left.peek().copied().filter(char::is_ascii_digit) {
                    x_digits.push(digit);
                    left.next();
                }
                let mut y_digits = String::new();
                while let Some(digit) = right.peek().copied().filter(char::is_ascii_digit) {
                    y_digits.push(digit);
                    right.next();
                }
                let x_trimmed = x_digits.trim_start_matches('0');
                let y_trimmed = y_digits.trim_start_matches('0');
                let order = x_trimmed
                    .len()
                    .cmp(&y_trimmed.len())
                    .then_with(|| x_trimmed.cmp(y_trimmed));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                left.next();
                right.next();
            }
        }
    }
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
        assert_eq!(names(&first), names(&refresh(&first, 0, by(Order::Random)).unwrap()));
    }

    #[test]
    fn a_refresh_keeps_the_selected_file() {
        let fixture = Fixture::new("refresh", FILES);
        let folder = fixture.open(by(Order::Name));
        fixture.write("0.jpg", 1, 0);
        let refreshed = refresh(&folder, 2, by(Order::Name)).unwrap();
        assert_eq!((names(&refreshed)[refreshed.selected].as_str(), refreshed.selected), ("a.png", 3));
        // The next file takes the place of one that is gone.
        std::fs::remove_file(fixture.0.join("a.png")).unwrap();
        let refreshed = refresh(&refreshed, 3, by(Order::Name)).unwrap();
        assert_eq!(names(&refreshed)[refreshed.selected], "b.mp4");
        std::fs::remove_file(fixture.0.join("b.mp4")).unwrap();
        let refreshed = refresh(&refreshed, 3, by(Order::Name)).unwrap();
        assert_eq!(names(&refreshed)[refreshed.selected], "10.jpg");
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
}
