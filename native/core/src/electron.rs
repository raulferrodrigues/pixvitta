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
    let read = |name: &str| -> Option<Value> { serde_json::from_slice(&std::fs::read(directory.join(name)).ok()?).ok() };
    let mut library = Map::new();
    if let Some(Value::Object(stored)) = read("settings.json") {
        library.insert("settings".into(), settings(stored));
    }
    if let Some(Value::Array(stored)) = read("recent-sources.json") {
        library.insert("recent".into(), stored.into_iter().map(recent).collect());
    }
    if let Some(Value::Object(stored)) = read("folder-settings.json") {
        let folder = |(location, stored): (String, Value)| match stored {
            Value::Object(stored) => Some(json!({ "location": location, "settings": settings(stored) })),
            _ => None,
        };
        library.insert("folders".into(), stored.into_iter().filter_map(folder).collect());
    }
    (!library.is_empty()).then_some(library)
}

/// The app's settings, or a folder's. What isn't here has the same name in both
/// apps.
fn settings(stored: Map<String, Value>) -> Value {
    let mut settings = Map::new();
    for (name, value) in stored {
        let name = match name.as_str() {
            "videoLoopByDefault" => "videoLoop",
            "showVideoControls" => "videoControls",
            "unobtrusiveViewerControls" => "autoHideControls",
            "viewerLayout" => "layout",
            "mediaScaleMode" => "mediaSize",
            // Its old name, which stays in the file until a setting changes.
            "videoScaleMode" => {
                settings.entry("mediaSize").or_insert(value);
                continue;
            }
            "fileOrder" => {
                settings.insert(name, file_order(value));
                continue;
            }
            _ => {
                settings.insert(name, value);
                continue;
            }
        };
        settings.insert(name.into(), value);
    }
    Value::Object(settings)
}

/// With the old names for some, which stay in the file like the one above.
fn file_order(stored: Value) -> Value {
    match stored.as_str() {
        Some("none" | "name-asc" | "name-desc") => "name".into(),
        Some("modified-newest" | "modified-oldest") => "modified".into(),
        _ => stored,
    }
}

/// A source has its location and title under the same names in both apps. The
/// ID of a mix has another form here, and nothing else refers to it.
fn recent(stored: Value) -> Value {
    if stored.get("kind").and_then(Value::as_str) != Some("mix") {
        return stored;
    }
    json!({
        "mix": format!("{:x}", new_id()),
        "sources": stored["members"],
        "name": stored["name"],
        "pinned": stored["pinned"],
    })
}
