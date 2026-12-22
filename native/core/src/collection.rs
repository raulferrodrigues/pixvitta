//! What the viewer shows: the media items loaded from a source, as they were
//! at the time. The UIs only know collections, and not where one is from.

use crate::folder::Folder;
use crate::sniff::Kind;
use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub struct Collection {
    pub folder: Folder,
    /// What to call it, as text.
    pub title: CString,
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
        let items: Vec<_> = folder
            .entries
            .iter()
            .map(|entry| Item { id: id((&entry.path, entry.stamp)), name: file_name(&entry.path) })
            .collect();
        Collection {
            title: file_name(&folder.location),
            places: items.iter().enumerate().map(|(index, item)| (item.id, index)).collect(),
            items,
            folder,
        }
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

    pub fn path(&self, index: usize) -> Option<&CStr> {
        self.folder.entries.get(index).map(|entry| entry.path.as_c_str())
    }

    /// What the item is. The first call for a file may read its first bytes.
    pub fn kind(&self, index: usize) -> Option<Kind> {
        self.folder.entries.get(index).map(|entry| entry.kind())
    }

    /// What the item is as far as it is known without reading its file.
    pub fn listed_kind(&self, index: usize) -> Option<Kind> {
        self.folder.entries.get(index).map(|entry| entry.listed())
    }
}

fn id(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish().max(1)
}

/// The last part of a path as text. The root folder has none, so it is
/// called by its path.
fn file_name(path: &CStr) -> CString {
    let path = Path::new(OsStr::from_bytes(path.to_bytes()));
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    CString::new(name.as_ref()).unwrap_or_default()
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
