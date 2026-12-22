//! What the viewer shows: the media items of one or more sources, as they
//! were when the sources were loaded. The UIs only know collections, and not
//! where an item is from.
//!
//! Several sources together are a mix. Their items take turns, in the order the
//! sources were added (a1, b1, a2, b2, ...), and a source that runs out drops
//! out. Collections share the sources they have in common, so adding one to a
//! mix doesn't load the others again or stop what they are fetching.

use crate::downloads;
use crate::folder::Folder;
use crate::image::{self, DecodeError};
use crate::library::LoadError;
use crate::recents::mix_title;
use crate::sniff::Kind;
use crate::thumbnail::{Thumbnail, Thumbnailer};
use crate::view::Size;
use crate::web;
use crate::web::service::{Callback, Fetch, Fetched, Page, Part};
use crate::web::source::name_for_type;
use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// How wide an image is taken to be when its site only has a thumbnail to go
/// by: what E-Hentai scales its images to.
const GUESSED_WIDTH: u32 = 1280;

/// What a source is, with all there is in it.
pub enum Content {
    Folder(Folder),
    Web(Page),
    /// It hasn't loaded yet, as its last try failed.
    Nothing,
}

/// A source as it was when it was loaded.
pub struct Source {
    pub content: Content,
    /// The folder's path, or the address.
    pub location: CString,
    /// What to call it, as text.
    pub title: CString,
    /// The site, and how much is there. None for a folder.
    pub origin: Option<CString>,
    /// The item to show first.
    pub selected: usize,
    items: Vec<Item>,
}

struct Item {
    id: u64,
    /// As text, also when the file's name isn't valid UTF-8.
    name: CString,
}

impl Source {
    pub fn from_folder(folder: Folder) -> Source {
        let item = |entry: &crate::folder::Entry| Item { id: id((&entry.path, entry.stamp)), name: file_name(&entry.path) };
        Source {
            items: folder.entries.iter().map(item).collect(),
            location: folder.location.clone(),
            title: file_name(&folder.location),
            origin: None,
            selected: folder.selected,
            content: Content::Folder(folder),
        }
    }

    pub fn from_page(page: Page) -> Source {
        let item = |item: &web::source::Item| Item { id: id((&page.location, &item.key)), name: text(&item.name) };
        Source {
            items: page.items.iter().map(item).collect(),
            location: text(&page.location),
            title: text(&page.title),
            origin: Some(text(&page.origin)),
            selected: page.selected,
            content: Content::Web(page),
        }
    }

    /// One that couldn't be loaded, under what it was called before.
    pub fn missing(location: CString, title: CString) -> Source {
        Source { content: Content::Nothing, location, title, origin: None, selected: 0, items: Vec::new() }
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    /// The name of the item at a place.
    pub fn name(&self, place: usize) -> &CStr {
        &self.items[place].name
    }

    pub fn id(&self, place: usize) -> u64 {
        self.items[place].id
    }

    pub fn page(&self) -> Option<&Page> {
        match &self.content {
            Content::Web(page) => Some(page),
            _ => None,
        }
    }
}

/// A source in a collection.
#[derive(Clone)]
pub struct Member {
    pub source: Arc<Source>,
    /// Why it couldn't be loaded the last time. It has the items it had
    /// before.
    pub error: Option<LoadError>,
}

impl From<Source> for Member {
    fn from(source: Source) -> Member {
        Member { source: Arc::new(source), error: None }
    }
}

pub struct Collection {
    /// Only `of` can make it empty.
    pub members: Vec<Member>,
    pub title: CString,
    /// The item to show first.
    pub selected: usize,
    /// Names the mix while it is open, and where it is saved. One that is
    /// down to a single source is still a mix.
    pub mix: Option<u64>,
    /// A source opened or added for the first time, by its place. For the
    /// recents.
    pub added: Option<usize>,
    /// Whether the mix has other sources than when it was saved.
    pub changed: bool,
    /// Where each item is from: its member, and its place there.
    items: Vec<(usize, usize)>,
    /// Where each item is, by ID.
    places: HashMap<u64, usize>,
}

impl Collection {
    /// A single source by itself.
    pub fn alone(source: Source) -> Collection {
        let selected = source.selected;
        Collection { selected, added: Some(0), ..Collection::new(vec![source.into()], None) }
    }

    pub fn new(members: Vec<Member>, mix: Option<u64>) -> Collection {
        let longest = members.iter().map(|member| member.source.count()).max().unwrap_or(0);
        let turn = |place: usize| {
            let sources = members.iter().enumerate();
            sources.filter(move |(_, member)| place < member.source.count()).map(move |(index, _)| (index, place))
        };
        let items: Vec<_> = (0..longest).flat_map(turn).collect();
        let id = |(member, place): &(usize, usize)| members[*member].source.items[*place].id;
        let places = items.iter().enumerate().map(|(index, item)| (id(item), index)).collect();
        let titles: Vec<_> = members.iter().map(|member| member.source.title.as_c_str()).collect();
        let title = mix_title(&titles);
        Collection { title, members, selected: 0, mix, added: None, changed: false, items, places }
    }

    /// A list of items that needn't be all of what their sources have.
    pub fn of(items: impl Iterator<Item = (Arc<Source>, usize)>) -> Collection {
        let mut list = Collection::new(Vec::new(), None);
        for (source, place) in items {
            let known = list.members.iter().position(|member| Arc::ptr_eq(&member.source, &source));
            let member = known.unwrap_or(list.members.len());
            list.places.insert(source.id(place), list.items.len());
            list.items.push((member, place));
            if known.is_none() {
                list.members.push(Member { source, error: None });
            }
        }
        list
    }

    /// Its source, if it isn't a mix.
    pub fn only(&self) -> Option<&Source> {
        match &self.members[..] {
            [member] => Some(&member.source),
            _ => None,
        }
    }

    /// Its folder, if it is one opened by itself. Only then does it have the
    /// settings the folder remembers.
    pub fn folder(&self) -> Option<&Folder> {
        match &self.only().filter(|_| self.mix.is_none())?.content {
            Content::Folder(folder) => Some(folder),
            _ => None,
        }
    }

    /// Whether it has files that can be put in another order.
    pub fn can_sort(&self) -> bool {
        self.members.iter().any(|member| matches!(member.source.content, Content::Folder(_)))
    }

    /// Whether its sites are fine with fetching everything there is.
    pub fn can_download_all(&self) -> bool {
        let allows = |member: &Member| match &member.source.content {
            Content::Folder(_) => false,
            Content::Web(page) => page.can_download_all,
            Content::Nothing => true,
        };
        self.count() > 0 && self.members.iter().all(allows)
    }

    pub fn is_member(&self, location: &CStr) -> bool {
        self.members.iter().any(|member| member.source.location.as_c_str() == location)
    }

    /// Keeps the item that was at `index` of `before` selected, or the one
    /// that took its place if it is gone.
    pub fn select_as(mut self, before: &Collection, index: usize) -> Collection {
        let same = self.find_same(before, index);
        self.selected = same.unwrap_or(index.min(self.count().saturating_sub(1)));
        self
    }

    /// Without the source at `gone`. The item at `index` stays selected. If
    /// it goes too, the next one that stays is, or else the one before.
    pub fn without(&self, gone: usize, index: usize) -> Collection {
        let mut members = self.members.clone();
        members.remove(gone);
        let stays = |index: &usize| self.items[*index].0 != gone;
        let index = index.min(self.count());
        let nearest = (index..self.count()).find(stays).or_else(|| (0..index).rev().find(stays));
        let collection = Collection { changed: true, ..Collection::new(members, self.mix) };
        collection.select_as(self, nearest.unwrap_or(0))
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    /// The source of an item, and the item's place there.
    pub fn place(&self, index: usize) -> Option<(usize, usize)> {
        self.items.get(index).copied()
    }

    fn at(&self, index: usize) -> Option<(&Source, usize)> {
        self.place(index).map(|(member, place)| (&*self.members[member].source, place))
    }

    /// Never 0. The same after a reload, unless the file has changed, and in
    /// a mix.
    pub fn id(&self, index: usize) -> Option<u64> {
        self.at(index).map(|(source, place)| source.items[place].id)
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
        self.at(index).map(|(source, place)| source.items[place].name.as_c_str())
    }

    /// The path of a file in a folder. An item from the web has to be
    /// fetched first.
    pub fn path(&self, index: usize) -> Option<&CStr> {
        match self.at(index)? {
            (Source { content: Content::Folder(folder), .. }, place) => Some(&folder.entries[place].path),
            _ => None,
        }
    }

    /// What the item is. The first call for a file may read its first bytes.
    pub fn kind(&self, index: usize) -> Option<Kind> {
        match self.at(index)? {
            (Source { content: Content::Folder(folder), .. }, place) => Some(folder.entries[place].kind()),
            _ => self.listed_kind(index),
        }
    }

    /// What the item is as far as it is known without reading its file.
    pub fn listed_kind(&self, index: usize) -> Option<Kind> {
        let (source, place) = self.at(index)?;
        match &source.content {
            Content::Folder(folder) => Some(folder.entries[place].listed()),
            Content::Web(page) => Some(page.items[place].kind),
            Content::Nothing => None,
        }
    }

    /// An item's size in pixels, if the source says.
    pub fn size(&self, index: usize) -> Option<Size> {
        let (source, place) = self.at(index)?;
        let (width, height) = source.page()?.items[place].size?;
        Some(Size { width: width.into(), height: height.into() })
    }

    /// Says which item is on screen, so its source can fetch what is around
    /// it ahead of time if it is on the web. The other sources of a mix stand
    /// by, each at the item that comes next.
    pub fn select(&self, index: usize) {
        let selected = self.place(index);
        for (member, source) in self.members.iter().map(|member| &member.source).enumerate() {
            let Some(page) = source.page() else {
                continue;
            };
            match selected {
                None => page.select(None),
                Some((owner, place)) if owner == member => page.select(Some(place)),
                Some((owner, place)) => {
                    let next = if member > owner { place } else { place + 1 };
                    page.stand_by(source.count().checked_sub(1).map(|last| next.min(last)));
                }
            }
        }
    }

    /// Takes the screen from another collection. Sources only that one has
    /// stop fetching ahead.
    pub fn replace(&self, before: &Collection, index: usize) {
        // First, so that what both want isn't dropped in between.
        self.select(index);
        let gone = |member: &&Member| !self.members.iter().any(|kept| Arc::ptr_eq(&kept.source, &member.source));
        for member in before.members.iter().filter(gone) {
            if let Some(page) = member.source.page() {
                page.select(None);
            }
        }
    }

    /// Gets an item's file, or its thumbnail's. A file in a folder is there
    /// at once, and `done` is not called.
    pub fn fetch(&self, index: usize, part: Part, done: Option<Callback>) -> Option<ItemFile> {
        let (source, place) = self.at(index)?;
        match &source.content {
            Content::Folder(_) if part == Part::Link => None,
            Content::Folder(folder) => Some(ItemFile::Here(folder.entries[place].path.clone())),
            Content::Web(page) => {
                let size = page.items[place].size;
                Some(ItemFile::Fetched {
                    fetch: page.fetch(place, part, done),
                    size,
                    name: source.items[place].name.clone(),
                    path: Default::default(),
                    named: Default::default(),
                })
            }
            Content::Nothing => None,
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
        name: CString,
        /// The path or the address, once it is asked for.
        path: OnceLock<CString>,
        named: OnceLock<Option<CString>>,
    },
}

impl ItemFile {
    /// None while it is on its way.
    pub fn path(&self) -> Option<web::Result<&CStr>> {
        match self {
            ItemFile::Here(path) => Some(Ok(path)),
            ItemFile::Fetched { fetch, path, .. } => Some(fetch.result()?.map(|fetched| {
                let bytes = || match fetched {
                    Fetched::File(file) => file.path.into_os_string().into_vec(),
                    Fetched::Link(link) => link.into_bytes(),
                };
                path.get_or_init(|| CString::new(bytes()).unwrap_or_default()).as_c_str()
            })),
        }
    }

    /// The file under the item's own name, to give to other apps. One from
    /// the web gets such a name beside the cached file, until this is asked
    /// for another item or the app starts again.
    pub fn named_path(&self) -> Option<&CStr> {
        match self {
            ItemFile::Here(path) => Some(path),
            ItemFile::Fetched { fetch, name, named, .. } => {
                let Some(Ok(Fetched::File(file))) = fetch.result() else {
                    return None;
                };
                let path = named.get_or_init(|| {
                    let name = downloads::file_name(&name_for_type(&name.to_string_lossy(), &file.content_type));
                    let path = file.give_name(&name).inspect_err(|error| eprintln!("Pixvitta: {error}"));
                    path.ok().and_then(|path| CString::new(path.into_os_string().into_vec()).ok())
                });
                path.as_deref()
            }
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
    use crate::web::fake::Scratch;

    /// A folder with files of the given names.
    fn source(scratch: &Scratch, name: &str, files: &str) -> Source {
        let path = scratch.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        for file in files.split(' ').filter(|file| !file.is_empty()) {
            std::fs::write(path.join(format!("{file}.jpg")), file).unwrap();
        }
        Source::from_folder(folder::open(&path, Options::default()).ok().unwrap())
    }

    fn names(collection: &Collection) -> String {
        let names = (0..collection.count()).map(|index| collection.name(index).unwrap().to_str().unwrap().replace(".jpg", ""));
        names.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_id_stays_with_an_item_until_its_file_changes() {
        let scratch = Scratch::new("collection-ids");
        let before = Collection::alone(source(&scratch, "one", "b c"));
        std::fs::write(scratch.0.join("one/c.jpg"), "changed").unwrap();
        let after = Collection::alone(source(&scratch, "one", "a"));
        assert_eq!(after.find(before.id(0).unwrap()), Some(1));
        assert_eq!(after.find(before.id(1).unwrap()), None);
        assert_eq!((after.find_same(&before, 0), after.find_same(&before, 1)), (Some(1), Some(2)));
        assert_eq!(before.find_same(&after, 0), None);
        assert_eq!(after.name(1).unwrap(), c"b.jpg");
        assert_eq!((before.id(2), before.count()), (None, 2));
    }

    #[test]
    fn the_sources_of_a_mix_take_turns() {
        let scratch = Scratch::new("collection-mix");
        let member = |name, files| Member::from(source(&scratch, name, files));
        let mix = Collection::new(vec![member("a", "a1 a2 a3"), member("b", ""), member("c", "c1 c2")], Some(1));
        assert_eq!(names(&mix), "a1 c1 a2 c2 a3");
        assert_eq!((mix.title.as_c_str(), mix.place(3)), (c"a + 2 more", Some((2, 1))));
        // An item is the same one in a mix as by itself.
        let alone = Collection::alone(source(&scratch, "c", ""));
        assert_eq!(mix.find(alone.id(1).unwrap()), Some(3));
    }

    #[test]
    fn the_nearest_item_that_stays_is_selected_when_a_source_goes() {
        let scratch = Scratch::new("collection-without");
        let member = |name, files| Member::from(source(&scratch, name, files));
        let mix = Collection::new(vec![member("a", "a1 a2"), member("b", "b1 b2 b3")], Some(1));
        assert_eq!(names(&mix), "a1 b1 a2 b2 b3");
        let left = |gone, index| {
            let left = mix.without(gone, index);
            left.name(left.selected).unwrap().to_str().unwrap().replace(".jpg", "")
        };
        assert_eq!((left(1, 1), left(1, 4), left(0, 0), left(0, 3)), ("a2".into(), "a2".into(), "b1".into(), "b2".into()));
    }
}
