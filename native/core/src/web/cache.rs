//! Files downloaded from the web, on disk for as long as the app runs, so
//! going back to one doesn't request it again.
//!
//! Files never change once they are here. The least recently used go when
//! there are too many, but not one used in the last minute: someone may be
//! about to open it.

use super::transport::Response;
use super::{Error, Result};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const PROTECTED: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedFile {
    pub path: PathBuf,
    /// The MIME type the site gave it.
    pub content_type: String,
    pub bytes: u64,
}

impl CachedFile {
    /// Makes the file available under another name too, in a folder of its
    /// own. The last file that got one loses it, but not what has it open.
    pub fn give_name(&self, name: &str) -> std::io::Result<PathBuf> {
        let files = self.path.parent().unwrap_or(Path::new("/"));
        let named = files.join("named");
        match std::fs::remove_dir_all(&named) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        // Not the same path again, as other apps may remember what was there.
        let directory = named.join(format!("{:x}", crate::library::new_id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join(name);
        std::fs::hard_link(&self.path, &path).or_else(|_| std::fs::copy(&self.path, &path).map(drop))?;
        Ok(path)
    }
}

struct Entry {
    file: CachedFile,
    used: Instant,
}

pub struct Cache {
    directory: PathBuf,
    max_bytes: u64,
    entries: RefCell<HashMap<String, Entry>>,
    /// Numbers the files being written.
    writes: Cell<u64>,
    /// Held while the app runs, so no other one uses the web.
    #[allow(dead_code)]
    lock: File,
}

impl Cache {
    /// Takes over a folder, and empties it of what the last run left. None if
    /// another process has locked the file `lock`. That process has its own
    /// broker, so two of them would send twice what a site allows.
    ///
    /// The user may clear the folder at any time, and a lock on a deleted file
    /// stops nobody, so `lock` must not be in it.
    pub fn open(directory: &Path, lock: &Path) -> std::io::Result<Option<Cache>> {
        Cache::with_limit(directory, lock, MAX_BYTES)
    }

    fn with_limit(directory: &Path, lock: &Path, max_bytes: u64) -> std::io::Result<Option<Cache>> {
        if let Some(parent) = lock.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let lock = File::create(lock)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
        let files = directory.join("files");
        match std::fs::remove_dir_all(&files) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => std::fs::create_dir_all(&files)?,
        }
        Ok(Some(Cache {
            directory: files,
            max_bytes,
            entries: RefCell::default(),
            writes: Cell::new(0),
            lock,
        }))
    }

    pub fn find(&self, key: &str) -> Option<CachedFile> {
        let mut entries = self.entries.borrow_mut();
        let entry = entries.get_mut(key)?;
        // The user may have cleared the cache folder.
        if !std::fs::metadata(&entry.file.path).is_ok_and(|metadata| metadata.len() == entry.file.bytes) {
            entries.remove(key);
            return None;
        }
        entry.used = Instant::now();
        Some(entry.file.clone())
    }

    /// Writes a response's body as it arrives. The file is there for others
    /// only once it is complete; dropping the future leaves nothing.
    pub async fn store(&self, key: &str, content_type: String, mut response: Response) -> Result<CachedFile> {
        let mut partial = self.partial()?;
        while let Some(chunk) = response.body.next().await {
            let chunk = chunk.map_err(|error| Error::unavailable(format!("the download broke off: {error}")))?;
            partial.write(&chunk)?;
        }
        self.commit(key, content_type, partial)
    }

    pub fn store_bytes(&self, key: &str, content_type: String, bytes: &[u8]) -> Result<CachedFile> {
        let mut partial = self.partial()?;
        partial.write(bytes)?;
        self.commit(key, content_type, partial)
    }

    fn partial(&self) -> Result<Partial> {
        let number = self.writes.replace(self.writes.get() + 1);
        // The user may have cleared the cache folder.
        std::fs::create_dir_all(&self.directory).map_err(unwritable)?;
        let path = self.directory.join(format!("part-{number}"));
        let file = File::create(&path).map_err(unwritable)?;
        Ok(Partial { path, file, bytes: 0 })
    }

    fn commit(&self, key: &str, content_type: String, partial: Partial) -> Result<CachedFile> {
        if partial.bytes == 0 {
            return Err(Error::invalid_response("the file is empty"));
        }
        let name: String = Sha256::digest(key)[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let file = CachedFile {
            path: self.directory.join(name),
            content_type,
            bytes: partial.bytes,
        };
        std::fs::rename(&partial.path, &file.path).map_err(unwritable)?;
        self.entries.borrow_mut().insert(
            key.to_string(),
            Entry {
                file: file.clone(),
                used: Instant::now(),
            },
        );
        self.evict();
        Ok(file)
    }

    fn evict(&self) {
        let mut entries = self.entries.borrow_mut();
        let mut total: u64 = entries.values().map(|entry| entry.file.bytes).sum();
        while total > self.max_bytes {
            let oldest = entries.iter().min_by_key(|(_, entry)| entry.used);
            let Some(key) = oldest
                .filter(|(_, entry)| entry.used.elapsed() >= PROTECTED)
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            if let Some(entry) = entries.remove(&key) {
                total -= entry.file.bytes;
                let _ = std::fs::remove_file(entry.file.path);
            }
        }
    }
}

fn unwritable(error: std::io::Error) -> Error {
    Error::unavailable(format!("could not write to the cache: {error}"))
}

/// A file being written, deleted unless it is renamed first.
struct Partial {
    path: PathBuf,
    file: File,
    bytes: u64,
}

impl Partial {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.file.write_all(bytes).map_err(unwritable)?;
        self.bytes += bytes.len() as u64;
        Ok(())
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::fake::Scratch;

    #[tokio::test(start_paused = true)]
    async fn the_least_recently_used_go_first_but_not_right_after_use() {
        let scratch = Scratch::new("cache-eviction");
        let folder = scratch.0.join("web");
        let cache = Cache::with_limit(&folder, &scratch.0.join("lock"), 25).unwrap().unwrap();
        let store = |key: &str| cache.store_bytes(key, "image/png".into(), &[0; 10]).unwrap();
        let first = store("a");
        store("b");
        tokio::time::advance(Duration::from_secs(61)).await;
        assert!(cache.find("a").is_some());
        // "b" has not been used for a minute.
        store("c");
        assert!(cache.find("b").is_none());
        // Over the limit, but everything else was just used.
        store("d");
        assert!(["a", "c", "d"].iter().all(|key| cache.find(key).is_some()));
        std::fs::remove_file(first.path).unwrap();
        assert!(cache.find("a").is_none());
        // The user may clear the whole folder.
        std::fs::remove_dir_all(&folder).unwrap();
        store("a");
        assert!(cache.find("a").is_some());
    }

    #[test]
    fn a_file_can_have_a_name_of_its_own() {
        let scratch = Scratch::new("cache-names");
        let cache = Cache::open(&scratch.0.join("web"), &scratch.0.join("lock")).unwrap().unwrap();
        let store = |key: &str| cache.store_bytes(key, "image/png".into(), key.as_bytes()).unwrap();
        let first = store("a").give_name("first.png").unwrap();
        let second = store("b").give_name("second.png").unwrap();
        assert!(second.ends_with("second.png") && !first.exists());
        assert_eq!(std::fs::read(&second).unwrap(), b"b");
    }

    #[test]
    fn one_process_at_a_time() {
        let scratch = Scratch::new("cache-lock");
        let open = || Cache::open(&scratch.0.join("web"), &scratch.0.join("lock")).unwrap();
        let first = open().unwrap();
        assert!(open().is_none());
        drop(first);
        assert!(open().is_some());
    }

    #[test]
    fn clearing_the_folder_lets_no_other_process_in() {
        let scratch = Scratch::new("cache-cleared");
        let folder = scratch.0.join("web");
        let open = || Cache::open(&folder, &scratch.0.join("lock")).unwrap();
        let first = open().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let file = first.store_bytes("a", "image/png".into(), b"a").unwrap();
        assert!(open().is_none());
        assert!(file.path.exists());
    }
}
