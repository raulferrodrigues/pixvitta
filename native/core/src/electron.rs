//! What the Electron app remembers, for the first start of someone who used it.
//! Its files are only read, so that app stays as it was.
//!
//! The ExHentai account isn't among them: Chromium keeps it.

use crate::library::new_id;
use serde_json::{json, Map, Value};
use std::path::Path;

/// Its settings, recent sources and mixes, and what its folders remember, laid
/// out as in this app's own file, whose reader skips what isn't valid.
/// `directory` is the Electron app's own folder. None if it has nothing there.
pub fn library(directory: &Path) -> Option<Map<String, Value>> {
    let read = |name: &str| -> Option<Value> {
        let stored = std::fs::read(directory.join(name)).ok()?;
        serde_json::from_str(&without_halves(&String::from_utf8_lossy(&stored))).ok()
    };
    let mut library = Map::new();
    if let Some(Value::Object(stored)) = read("settings.json") {
        library.insert("settings".into(), settings(&stored));
    }
    if let Some(Value::Array(stored)) = read("recent-sources.json") {
        library.insert("recent".into(), stored.iter().filter_map(recent).collect());
    }
    if let Some(Value::Object(stored)) = read("folder-settings.json") {
        let folder = |(location, stored): (String, Value)| match stored {
            Value::Object(stored) => Some(json!({ "location": location, "settings": settings(&stored) })),
            _ => None,
        };
        library.insert("folders".into(), stored.into_iter().filter_map(folder).collect());
    }
    (!library.is_empty()).then_some(library)
}

/// JSON without the escapes that are half of a character. The Electron app
/// writes one when it cuts the long name of a mix inside an emoji. It reads
/// that again, but `serde_json` would refuse the whole file.
fn without_halves(json: &str) -> String {
    let unit = |escape: &str| u16::from_str_radix(escape.strip_prefix("\\u")?.get(..4)?, 16).ok();
    let mut whole = String::with_capacity(json.len());
    let mut rest = json;
    while let Some(at) = rest.find('\\') {
        let (before, escape) = rest.split_at(at);
        whole.push_str(before);
        let (length, half) = match (unit(escape), escape.get(6..).and_then(unit)) {
            (Some(0xd800..=0xdbff), Some(0xdc00..=0xdfff)) => (12, false),
            (Some(0xd800..=0xdfff), _) => (6, true),
            // With what it escapes, which may be a backslash.
            _ => (escape.chars().take(2).map(char::len_utf8).sum(), false),
        };
        let (escape, after) = escape.split_at(length);
        if !half {
            whole.push_str(escape);
        }
        rest = after;
    }
    whole + rest
}

/// What each setting is called there and here. A later one goes before an
/// earlier one of the same name here: `videoScaleMode` is an old name, which
/// stays in the file until a setting changes.
const SETTINGS: [(&str, &str); 15] = [
    ("fileOrder", "fileOrder"),
    ("reverseFileOrder", "reverseFileOrder"),
    ("includeHidden", "includeHidden"),
    ("wrapNavigation", "wrapNavigation"),
    ("viewerLayout", "layout"),
    ("videoScaleMode", "mediaSize"),
    ("mediaScaleMode", "mediaSize"),
    ("viewMode", "viewMode"),
    ("unobtrusiveViewerControls", "autoHideControls"),
    ("glowEffects", "glowEffects"),
    ("showVideoControls", "videoControls"),
    ("videoAutoplay", "videoAutoplay"),
    ("videoLoopByDefault", "videoLoop"),
    ("videoMuted", "videoMuted"),
    ("videoVolume", "videoVolume"),
];

/// The app's settings, or a folder's.
fn settings(stored: &Map<String, Value>) -> Value {
    let setting = |(there, here): (&str, &str)| {
        let value = stored.get(there)?;
        // Old values stay in the file like the old name.
        let value = match (there, value.as_str()) {
            ("fileOrder", Some("none" | "name-asc" | "name-desc")) => "name".into(),
            ("fileOrder", Some("modified-newest" | "modified-oldest")) => "modified".into(),
            _ => value.clone(),
        };
        Some((here.to_string(), value))
    };
    Value::Object(SETTINGS.into_iter().filter_map(setting).collect())
}

/// The ID of a mix has another form here, and nothing else refers to it.
fn recent(stored: &Value) -> Option<Value> {
    if stored.get("kind").and_then(Value::as_str) != Some("mix") {
        return source(stored);
    }
    let members = stored.get("members")?.as_array()?;
    Some(json!({
        "mix": format!("{:x}", new_id()),
        "sources": members.iter().filter_map(source).collect::<Vec<_>>(),
        "name": stored["name"],
        "pinned": stored["pinned"],
    }))
}

fn source(stored: &Value) -> Option<Value> {
    let text = |name: &str| stored.get(name)?.as_str().filter(|text| !text.trim().is_empty());
    Some(json!({ "location": text("location")?, "title": text("title")? }))
}
