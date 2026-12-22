//! What the viewer shows: the media items loaded from a source, as they were
//! at the time. The UIs only know collections, and not where one is from.

use crate::folder::Folder;
use crate::image::{self, DecodeError};
use crate::sniff::Kind;
use crate::thumbnail::{Thumbnail, Thumbnailer};
use crate::view::Size;
use crate::web;
use crate::web::service::{Callback, Fetch, Page, Part};
use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// How wide an image is taken to be when its site only has a thumbnail to go
/// by: what E-Hentai scales its images to.
const GUESSED_WIDTH: u32 = 1280;

/// Where a collection is from.
pub enum Source {
    Folder(Folder),
    Web(Page),
}

pub struct Collection {
    pub source: Source,
    /// The folder's path, or the address.
    pub location: CString,
    /// What to call it, as text.
    pub title: CString,
    /// The site, and how much is there. None for a folder.
    pub origin: Option<CString>,
    /// The item to show first.
    pub selected: usize,
    items: Vec<Item>,
    /// Where each item is, by ID.
    places: HashMap<u64, usize>,
}

struct Item {
    id: u64,
    /// As text, also when the file's name isn't valid UTF-8.
    name: CString,
}

impl Collection {
    pub fn from_folder(folder: Folder) -> Collection {
        let item = |entry: &crate::folder::Entry| Item { id: id((&entry.path, entry.stamp)), name: file_name(&entry.path) };
        let items = folder.entries.iter().map(item).collect();
        let (location, title, selected) = (folder.location.clone(), file_name(&folder.location), folder.selected);
        Collection::new(Source::Folder(folder), location, title, None, selected, items)
    }

    pub fn from_page(page: Page) -> Collection {
        let item = |item: &web::source::Item| Item { id: id((&page.location, &item.key)), name: text(&item.name) };
        let items = page.items.iter().map(item).collect();
        let (location, title, origin) = (text(&page.location), text(&page.title), text(&page.origin));
        let selected = page.selected;
        Collection::new(Source::Web(page), location, title, Some(origin), selected, items)
    }

    fn new(
        source: Source,
        location: CString,
        title: CString,
        origin: Option<CString>,
        selected: usize,
        items: Vec<Item>,
    ) -> Collection {
        let places = items.iter().enumerate().map(|(index, item)| (item.id, index)).collect();
        Collection { source, location, title, origin, selected, items, places }
    }

    /// Its folder, if it is from one.
    pub fn folder(&self) -> Option<&Folder> {
        match &self.source {
            Source::Folder(folder) => Some(folder),
            Source::Web(_) => None,
        }
    }

    /// Keeps the item that was at `index` of `before` selected, or the one
    /// that took its place if it is gone.
    pub fn select_as(mut self, before: &Collection, index: usize) -> Collection {
        let same = before.id(index).and_then(|id| self.find(id));
        self.selected = same.unwrap_or(index.min(self.count().saturating_sub(1)));
        self
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    /// Never 0. The same after a reload, unless the file has changed.
    pub fn id(&self, index: usize) -> Option<u64> {
        self.items.get(index).map(|item| item.id)
    }

    pub fn find(&self, id: u64) -> Option<usize> {
        self.places.get(&id).copied()
    }

    /// Where an item of an earlier collection is in this one. A file that has
    /// changed has another ID, and is found by its path.
    pub fn find_same(&self, before: &Collection, index: usize) -> Option<usize> {
        let same = before.id(index).and_then(|id| self.find(id));
        let path = before.path(index);
        same.or_else(|| (0..self.count()).find(|&index| path.is_some() && self.path(index) == path))
    }

    pub fn name(&self, index: usize) -> Option<&CStr> {
        self.items.get(index).map(|item| item.name.as_c_str())
    }

    /// The path of a file in a folder. An item from the web has to be
    /// fetched first.
    pub fn path(&self, index: usize) -> Option<&CStr> {
        self.folder()?.entries.get(index).map(|entry| entry.path.as_c_str())
    }

    /// What the item is. The first call for a file may read its first bytes.
    pub fn kind(&self, index: usize) -> Option<Kind> {
        match &self.source {
            Source::Folder(folder) => folder.entries.get(index).map(|entry| entry.kind()),
            Source::Web(_) => self.listed_kind(index),
        }
    }

    /// What the item is as far as it is known without reading its file.
    pub fn listed_kind(&self, index: usize) -> Option<Kind> {
        match &self.source {
            Source::Folder(folder) => folder.entries.get(index).map(|entry| entry.listed()),
            Source::Web(page) => page.items.get(index).map(|item| item.kind),
        }
    }

    /// An item's size in pixels, if the source says.
    pub fn size(&self, index: usize) -> Option<Size> {
        match &self.source {
            Source::Folder(_) => None,
            Source::Web(page) => {
                let (width, height) = page.items.get(index)?.size?;
                Some(Size { width: width.into(), height: height.into() })
            }
        }
    }

    /// Says which item is on screen, so a source on the web can fetch what
    /// is around it ahead of time.
    pub fn select(&self, index: usize) {
        if let Source::Web(page) = &self.source {
            page.select((index < self.count()).then_some(index));
        }
    }

    /// Gets an item's file, or its thumbnail's. A file in a folder is there
    /// at once, and `done` is not called.
    pub fn fetch(&self, index: usize, part: Part, done: Option<Callback>) -> Option<ItemFile> {
        match &self.source {
            Source::Folder(folder) => folder.entries.get(index).map(|entry| ItemFile::Here(entry.path.clone())),
            Source::Web(page) => {
                let size = page.items.get(index)?.size;
                Some(ItemFile::Fetched { fetch: page.fetch(index, part, done), size, path: Default::default() })
            }
        }
    }
}

/// An item's file: one that is in a folder, or one on its way from the web.
pub enum ItemFile {
    Here(CString),
    Fetched {
        fetch: Fetch,
        /// Of the item itself, in pixels, if the source says.
        size: Option<(u32, u32)>,
        /// The path, once it is asked for.
        path: std::sync::OnceLock<CString>,
    },
}

impl ItemFile {
    /// None while it is on its way.
    pub fn path(&self) -> Option<web::Result<&CStr>> {
        match self {
            ItemFile::Here(path) => Some(Ok(path)),
            ItemFile::Fetched { fetch, path, .. } => Some(fetch.result()?.map(|file| {
                path.get_or_init(|| CString::new(file.path.as_os_str().as_bytes()).unwrap_or_default()).as_c_str()
            })),
        }
    }

    /// The thumbnail of a file in a folder, as `Thumbnailer::load` gives it.
    /// One from the web is decoded as it is, and is not kept on disk after
    /// the app quits.
    pub fn thumbnail(&self, thumbnailer: &Thumbnailer, only_cached: bool) -> Result<Option<Thumbnail>, DecodeError> {
        let Some(Ok(path)) = self.path() else {
            return Err(DecodeError::Io);
        };
        let path = Path::new(OsStr::from_bytes(path.to_bytes()));
        match self {
            ItemFile::Here(_) if only_cached => Ok(thumbnailer.cached(path)),
            ItemFile::Here(_) => thumbnailer.load(path).map(Some),
            ItemFile::Fetched { size, .. } => {
                let picture = image::decode(path)?;
                let guess = f64::from(picture.height) * f64::from(GUESSED_WIDTH) / f64::from(picture.width.max(1));
                let (width, height) = size.unwrap_or((GUESSED_WIDTH, guess.round().max(1.0) as u32));
                Ok(Some(Thumbnail { picture, width, height }))
            }
        }
    }
}

/// Text for C, which can't have a NUL in it.
pub fn text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

fn id(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish().max(1)
}

/// The last part of a path as text. The root folder has none, so it is
/// called by its path.
pub fn file_name(path: &CStr) -> CString {
    let path = Path::new(OsStr::from_bytes(path.to_bytes()));
    text(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::{self, Options};

    #[test]
    fn an_id_stays_with_an_item_until_its_file_changes() {
        let path = std::env::temp_dir().join(format!("pixvitta-collection-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let write = |name: &str, bytes: usize| std::fs::write(path.join(name), vec![0; bytes]).unwrap();
        write("b.jpg", 1);
        write("c.jpg", 1);
        let load = || Collection::from_folder(folder::open(&path, Options::default()).ok().unwrap());
        let before = load();
        write("a.jpg", 1);
        write("c.jpg", 2);
        let after = load();
        std::fs::remove_dir_all(&path).unwrap();
        assert_eq!(after.find(before.id(0).unwrap()), Some(1));
        assert_eq!(after.find(before.id(1).unwrap()), None);
        assert_eq!((after.find_same(&before, 0), after.find_same(&before, 1)), (Some(1), Some(2)));
        assert_eq!(before.find_same(&after, 0), None);
        assert_eq!(after.name(1).unwrap(), c"b.jpg");
        assert_eq!((before.id(2), before.count()), (None, 2));
    }
}
