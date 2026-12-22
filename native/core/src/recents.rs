//! What was opened before: single sources, and the mixes the user has built.
//! `docs/recent-sources.md` has the rules, and `MAX_RECENT` is the only number
//! in them.
//!
//! Pinned mixes come first, then everything else, newest first. A mix is
//! written each time it changes, for as long as it is open. One that is down to
//! a single source leaves the list, and comes back with its name and pin if it
//! gets another before the app quits.

use crate::collection;
use crate::web::source::is_web_location;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{CStr, CString};

/// Pinned mixes don't count.
const MAX_RECENT: usize = 10;
const MAX_NAME: usize = 120;

/// One source, by itself or in a mix.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    /// A folder's path, or an address.
    pub location: CString,
    pub title: CString,
    pub web: bool,
}

impl Recent {
    /// Without a title it is called what a folder is.
    pub fn new(location: CString, title: Option<&str>) -> Recent {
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

    /// None if its path isn't UTF-8.
    fn stored(&self) -> Option<Value> {
        let location = self.location.to_str().ok()?;
        Some(match self.web {
            true => json!({ "location": location, "title": self.title.to_str().ok()? }),
            false => location.into(),
        })
    }
}

/// What the user gave a mix.
#[derive(Clone, Debug, Default, PartialEq)]
struct Label {
    name: Option<String>,
    pinned: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub id: u64,
    pub sources: Vec<Recent>,
    label: Label,
    /// Its name, or one made from its sources'.
    pub title: CString,
    /// What its sources are called.
    pub sources_text: CString,
}

impl Mix {
    fn new(id: u64, sources: Vec<Recent>, label: Label) -> Mix {
        let titles: Vec<_> = sources.iter().map(|source| source.title.as_c_str()).collect();
        let title = label.name.as_deref().map_or_else(|| mix_title(&titles), collection::text);
        let all: Vec<_> = titles.iter().map(|title| title.to_string_lossy()).collect();
        Mix { id, title, sources_text: collection::text(&all.join(", ")), sources, label }
    }

    fn from_stored(stored: &Value) -> Option<Mix> {
        let id = u64::from_str_radix(stored.get("mix")?.as_str()?, 16).ok().filter(|id| *id != 0)?;
        let sources = stored.get("sources")?.as_array()?.iter().filter_map(Recent::from_stored);
        let sources = distinct(sources.collect());
        let label = Label {
            name: stored.get("name").and_then(Value::as_str).and_then(valid_name),
            pinned: stored.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        };
        (sources.len() >= 2).then(|| Mix::new(id, sources, label))
    }

    fn stored(&self) -> Value {
        let sources: Vec<_> = self.sources.iter().filter_map(Recent::stored).collect();
        let mut stored = json!({ "mix": format!("{:x}", self.id), "pinned": self.label.pinned, "sources": sources });
        if let Some(name) = &self.label.name {
            stored["name"] = name.as_str().into();
        }
        stored
    }

    pub fn pinned(&self) -> bool {
        self.label.pinned
    }
}

/// What to call several sources together, or the one.
pub fn mix_title(titles: &[&CStr]) -> CString {
    let first = titles.first().map(|title| title.to_string_lossy()).unwrap_or_default();
    match titles {
        [] | [_] => collection::text(&first),
        [_, second] => collection::text(&format!("{first} + {}", second.to_string_lossy())),
        _ => collection::text(&format!("{first} + {} more", titles.len() - 1)),
    }
}

fn valid_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Each location once.
fn distinct(sources: Vec<Recent>) -> Vec<Recent> {
    let mut kept: Vec<Recent> = Vec::new();
    for source in sources {
        if !kept.iter().any(|other| other.location == source.location) {
            kept.push(source);
        }
    }
    kept
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Source(Recent),
    Mix(Mix),
}

impl Entry {
    fn pinned(&self) -> bool {
        matches!(self, Entry::Mix(mix) if mix.label.pinned)
    }

    fn is_source(&self, location: &CStr) -> bool {
        matches!(self, Entry::Source(source) if source.location.as_c_str() == location)
    }

    fn is_mix(&self, id: u64) -> bool {
        matches!(self, Entry::Mix(mix) if mix.id == id)
    }
}

#[derive(Default)]
pub struct Recents {
    /// In the order they are listed in.
    entries: Vec<Entry>,
    /// The labels of mixes that are down to one source.
    set_aside: HashMap<u64, Label>,
}

impl Recents {
    /// Skips what isn't valid, and nothing else.
    pub fn from_stored(stored: &[Value]) -> Recents {
        let mut recents = Recents::default();
        // The last one first, as each goes to the front.
        for stored in stored.iter().rev() {
            let entry = match stored.get("mix") {
                Some(_) => Mix::from_stored(stored).map(Entry::Mix),
                None => Recent::from_stored(stored).map(Entry::Source),
            };
            if let Some(entry) = entry {
                recents.put(entry);
            }
        }
        recents
    }

    pub fn stored(&self) -> Vec<Value> {
        let stored = |entry: &Entry| match entry {
            Entry::Source(source) => source.stored(),
            Entry::Mix(mix) => Some(mix.stored()),
        };
        self.entries.iter().filter_map(stored).collect()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn mix(&self, id: u64) -> Option<&Mix> {
        self.entries.iter().find_map(|entry| match entry {
            Entry::Mix(mix) if mix.id == id => Some(mix),
            _ => None,
        })
    }

    /// Makes an entry the newest of its kind, pinned or not, in place of what
    /// it was before.
    fn put(&mut self, entry: Entry) {
        self.entries.retain(|other| match &entry {
            Entry::Source(source) => !other.is_source(&source.location),
            Entry::Mix(mix) => !other.is_mix(mix.id),
        });
        let pinned = self.entries.iter().filter(|other| other.pinned()).count();
        let (place, most) = match entry.pinned() {
            true => (0, pinned + 1 + MAX_RECENT),
            false => (pinned, pinned + MAX_RECENT),
        };
        self.entries.insert(place, entry);
        self.entries.truncate(most);
    }

    /// A source was opened, or added to a mix. False if nothing changes. One
    /// that can't be stored isn't listed.
    pub fn add(&mut self, source: Recent) -> bool {
        let entry = Entry::Source(source);
        let newest = self.entries.iter().find(|entry| !entry.pinned());
        if newest == Some(&entry) || matches!(&entry, Entry::Source(source) if source.stored().is_none()) {
            return false;
        }
        self.put(entry);
        true
    }

    /// Writes the open mix as it is now.
    pub fn save_mix(&mut self, id: u64, sources: Vec<Recent>) {
        let sources = distinct(sources.into_iter().filter(|source| source.stored().is_some()).collect());
        let current = self.mix(id).map(|mix| mix.label.clone());
        if sources.len() < 2 {
            if let Some(label) = current {
                self.set_aside.insert(id, label);
                self.entries.retain(|entry| !entry.is_mix(id));
            }
            return;
        }
        let label = current.or_else(|| self.set_aside.remove(&id)).unwrap_or_default();
        self.put(Entry::Mix(Mix::new(id, sources, label)));
    }

    /// Unpinning makes the mix the newest of the rest, so that it doesn't
    /// drop off the list at once.
    pub fn pin(&mut self, id: u64, pinned: bool) {
        if let Some(mix) = self.mix(id).filter(|mix| mix.label.pinned != pinned) {
            let label = Label { pinned, ..mix.label.clone() };
            self.put(Entry::Mix(Mix::new(id, mix.sources.clone(), label)));
        }
    }

    /// Names a pinned mix. An empty name goes back to the one made from its
    /// sources.
    pub fn rename(&mut self, id: u64, name: &str) {
        for entry in &mut self.entries {
            match entry {
                Entry::Mix(mix) if mix.id == id && mix.label.pinned => {
                    let label = Label { name: valid_name(name), pinned: true };
                    *mix = Mix::new(id, std::mem::take(&mut mix.sources), label);
                }
                _ => {}
            }
        }
    }

    /// Forgets a source or a mix, and not the sources of the mix or the mixes
    /// with the source.
    pub fn forget(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str) -> Recent {
        Recent::new(CString::new(format!("/{name}")).unwrap(), None)
    }

    fn sources(names: &str) -> Vec<Recent> {
        names.split(' ').map(source).collect()
    }

    fn titles(recents: &Recents) -> Vec<String> {
        let title = |entry: &Entry| match entry {
            Entry::Source(source) => source.title.clone(),
            Entry::Mix(mix) => mix.title.clone(),
        };
        recents.entries.iter().map(|entry| title(entry).into_string().unwrap()).collect()
    }

    #[test]
    fn the_newest_come_first_and_pinned_mixes_stay_on_top() {
        let mut recents = Recents::default();
        recents.save_mix(1, sources("a b"));
        recents.save_mix(2, sources("a b c"));
        recents.pin(1, true);
        for name in ["x", "y", "x"] {
            recents.add(source(name));
        }
        assert_eq!(titles(&recents), ["a + b", "x", "y", "a + 2 more"]);
        assert!(!recents.add(source("x")));
        for index in 0..20 {
            recents.add(source(&index.to_string()));
        }
        assert_eq!((recents.entries.len(), titles(&recents)[0].as_str()), (11, "a + b"));
        recents.pin(1, false);
        assert_eq!((recents.entries.len(), titles(&recents)[0].as_str()), (10, "a + b"));
    }

    #[test]
    fn a_mix_keeps_its_name_and_pin_while_it_is_open() {
        let mut recents = Recents::default();
        recents.save_mix(1, sources("a b"));
        recents.rename(1, "not while it isn't pinned");
        assert_eq!(titles(&recents), ["a + b"]);
        recents.pin(1, true);
        recents.rename(1, "  Holidays ");
        recents.save_mix(1, sources("a"));
        assert_eq!(titles(&recents), [""; 0]);
        recents.save_mix(1, sources("a c"));
        assert_eq!(titles(&recents), ["Holidays"]);
        assert!(recents.mix(1).unwrap().pinned());
        recents.rename(1, " ");
        assert_eq!(titles(&recents), ["a + c"]);
    }

    #[test]
    fn what_is_stored_reads_back_and_the_rest_is_skipped() {
        let mut recents = Recents::default();
        recents.add(source("a"));
        recents.add(Recent::new(c"https://nhentai.net/g/1/".into(), Some("One")));
        recents.save_mix(0xab, sources("a b"));
        recents.pin(0xab, true);
        recents.rename(0xab, "Both");
        assert_eq!(Recents::from_stored(&recents.stored()).entries, recents.entries);
        let damaged = [
            json!(3),
            json!({"mix": "0", "sources": ["/a", "/b"]}),
            json!({"mix": "1", "sources": ["/a", "/a", 3]}),
            json!({"mix": "2", "sources": ["/a", 3, "/b"], "pinned": "yes", "name": 1}),
            json!("/c"),
        ];
        assert_eq!(titles(&Recents::from_stored(&damaged)), ["a + b", "c"]);
    }
}
