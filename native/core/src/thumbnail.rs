//! Small pictures of images and videos, kept on disk so a folder opens with
//! them the next time.
//!
//! A cached file is named by a hash of its source's path, size and
//! modification time, so a source that changes gets a new one. The oldest
//! are deleted once the cache is too big.

use crate::image::{self, Decoded, DecodeError};
use crate::sniff;
use ::image::codecs::jpeg::JpegEncoder;
use ::image::{DynamicImage, ImageFormat, RgbaImage};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Cursor, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// The shorter side of a thumbnail, enough for the widest filmstrip, unless
/// that makes the longer one too long.
const SHORT_SIDE: f64 = 320.0;
const LONG_SIDE: f64 = 1280.0;
/// Change it when thumbnails should be made again.
const VERSION: u8 = 2;
/// A cached file starts with this and the source's width and height, then
/// holds a JPEG, or a PNG for a picture with transparency.
const MAGIC: &[u8; 4] = b"PVT1";
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;

pub struct Thumbnail {
    pub picture: Decoded,
    /// The size of the source itself.
    pub width: u32,
    pub height: u32,
}

/// Calls may come from any thread.
pub struct Thumbnailer {
    /// None makes each thumbnail again when it is asked for.
    directory: Option<PathBuf>,
}

impl Thumbnailer {
    /// Trims the cache on a thread of its own.
    pub fn new(directory: Option<&Path>) -> Thumbnailer {
        let directory = directory.filter(|directory| std::fs::create_dir_all(directory).is_ok());
        if let Some(directory) = directory.map(Path::to_path_buf) {
            std::thread::spawn(move || trim(&directory, MAX_CACHE_BYTES));
        }
        Thumbnailer { directory: directory.map(Path::to_path_buf) }
    }

    /// The thumbnail if it is cached, without making it.
    pub fn cached(&self, path: &Path) -> Option<Thumbnail> {
        read(&self.cache_path(path)?)
    }

    pub fn load(&self, path: &Path) -> Result<Thumbnail, DecodeError> {
        let cache_path = self.cache_path(path);
        if let Some(thumbnail) = cache_path.as_deref().and_then(read) {
            return Ok(thumbnail);
        }
        let thumbnail = make(path)?;
        if let Some(cache_path) = cache_path {
            // Without room for it, it is made again next time.
            let _ = write(&cache_path, &thumbnail);
        }
        Ok(thumbnail)
    }

    fn cache_path(&self, path: &Path) -> Option<PathBuf> {
        let metadata = path.metadata().ok()?;
        let mut hash = Sha256::new();
        hash.update([VERSION]);
        hash.update(metadata.len().to_le_bytes());
        hash.update(metadata.mtime().to_le_bytes());
        hash.update(metadata.mtime_nsec().to_le_bytes());
        hash.update(path.as_os_str().as_bytes());
        let name: String = hash.finalize()[..16].iter().map(|byte| format!("{byte:02x}")).collect();
        Some(self.directory.as_ref()?.join(name))
    }
}

fn make(path: &Path) -> Result<Thumbnail, DecodeError> {
    let head = File::open(path).and_then(|mut file| sniff::head(&mut file)).map_err(|_| DecodeError::Io)?;
    let source = match sniff::format(&head) {
        Some(sniff::Format::Video) => crate::video_frame::decode(path)?,
        _ => image::decode(path)?,
    };
    let (width, height) = (source.width, source.height);
    let short = f64::from(width.min(height));
    let long = f64::from(width.max(height));
    let scale = (SHORT_SIDE / short).min(LONG_SIDE / long);
    if scale >= 1.0 {
        return Ok(Thumbnail { picture: source, width, height });
    }
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let mut source = RgbaImage::from_raw(width, height, source.rgba).ok_or(DecodeError::Decode)?;
    // Premultiplied, or the colour of transparent pixels gets into the average.
    image::premultiply(&mut source);
    let mut small = ::image::imageops::thumbnail(&source, side(width), side(height));
    image::unpremultiply(&mut small);
    let picture = Decoded { width: small.width(), height: small.height(), rgba: small.into_raw() };
    Ok(Thumbnail { picture, width, height })
}

fn read(path: &Path) -> Option<Thumbnail> {
    let data = std::fs::read(path).ok()?;
    let (header, picture) = data.split_at_checked(12)?;
    if &header[..4] != MAGIC {
        return None;
    }
    let number = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    let rgba = ::image::load_from_memory(picture).ok()?.into_rgba8();
    let picture = Decoded { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
    Some(Thumbnail { picture, width: number(4), height: number(8) })
}

fn write(path: &Path, thumbnail: &Thumbnail) -> std::io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let picture = &thumbnail.picture;
    let mut data = MAGIC.to_vec();
    data.extend(thumbnail.width.to_le_bytes());
    data.extend(thumbnail.height.to_le_bytes());
    let transparent = picture.rgba.chunks_exact(4).any(|pixel| pixel[3] != 255);
    let rgba = RgbaImage::from_raw(picture.width, picture.height, picture.rgba.clone());
    let rgba = DynamicImage::from(rgba.ok_or(std::io::ErrorKind::InvalidData)?);
    let mut encoded = Cursor::new(Vec::new());
    let result = if transparent {
        rgba.write_to(&mut encoded, ImageFormat::Png)
    } else {
        rgba.into_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut encoded, 88))
    };
    result.map_err(std::io::Error::other)?;
    data.extend(encoded.into_inner());
    // Through a temporary file, so nothing reads half of one.
    let temporary = path.with_extension(format!("{}-{}", std::process::id(), WRITES.fetch_add(1, Ordering::Relaxed)));
    let written = File::create(&temporary)
        .and_then(|mut file| file.write_all(&data))
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        // Its name is never used again.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// Deletes the oldest files until the cache is well under its limit.
fn trim(directory: &Path, limit: u64) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok().filter(|metadata| metadata.is_file())?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    if total <= limit {
        return;
    }
    files.sort();
    for (_, bytes, path) in files {
        if total <= limit / 4 * 3 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let path = std::env::temp_dir().join(format!("pixvitta-thumbnails-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Fixture(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn makes_a_thumbnail_once_per_version_of_a_file() {
        let fixture = Fixture::new("cache");
        let source = fixture.0.join("wide.png");
        let paint = |alpha: u8| {
            let pixel = ::image::Rgba([200, 100, 50, alpha]);
            RgbaImage::from_pixel(1280, 640, pixel).save(&source).unwrap();
        };
        for alpha in [255, 128] {
            paint(alpha);
            // The modification time may not move between two quick writes.
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(alpha.into());
            File::options().write(true).open(&source).unwrap().set_modified(time).unwrap();
            let thumbnailer = Thumbnailer { directory: Some(fixture.0.clone()) };
            assert!(thumbnailer.cached(&source).is_none());
            let made = thumbnailer.load(&source).ok().unwrap();
            let cached = thumbnailer.cached(&source).unwrap();
            for thumbnail in [made, cached] {
                assert_eq!((thumbnail.width, thumbnail.height), (1280, 640));
                assert_eq!((thumbnail.picture.width, thumbnail.picture.height), (640, 320));
                let pixel = &thumbnail.picture.rgba[..4];
                let close = |a: u8, b: u8| a.abs_diff(b) <= 3;
                assert!(close(pixel[0], 200) && close(pixel[1], 100) && close(pixel[2], 50) && close(pixel[3], alpha));
            }
        }
    }

    #[test]
    fn transparent_pixels_do_not_colour_the_edges() {
        let fixture = Fixture::new("edges");
        let source = fixture.0.join("edges.png");
        // Each pixel of the thumbnail is half white and half transparent black.
        let paint = |x, _| ::image::Rgba(if x % 2 == 0 { [255; 4] } else { [0; 4] });
        RgbaImage::from_fn(640, 640, paint).save(&source).unwrap();
        let thumbnail = Thumbnailer { directory: None }.load(&source).ok().unwrap();
        assert_eq!((thumbnail.picture.width, thumbnail.picture.height), (320, 320));
        assert!(thumbnail.picture.rgba.chunks_exact(4).all(|pixel| pixel == [255, 255, 255, 128]));
    }

    #[test]
    fn a_video_has_the_thumbnail_of_its_first_frame() {
        let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/samples/video/h264.mp4");
        let frame = crate::video_frame::decode(Path::new(sample)).ok().unwrap();
        let thumbnail = Thumbnailer { directory: None }.load(Path::new(sample)).ok().unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (frame.width, frame.height));
        // Not an empty frame.
        let first = &frame.rgba[..4];
        assert!(frame.rgba.chunks_exact(4).any(|pixel| pixel != first));
    }

    #[test]
    fn trims_the_oldest() {
        let fixture = Fixture::new("trim");
        for age in 0..8u64 {
            let path = fixture.0.join(age.to_string());
            std::fs::write(&path, [0; 100]).unwrap();
            let time = SystemTime::now() - std::time::Duration::from_secs(age * 60);
            File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
        }
        trim(&fixture.0, 800);
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 8);
        trim(&fixture.0, 400);
        let left = (0..8).filter(|age| fixture.0.join(age.to_string()).exists());
        assert_eq!(left.collect::<Vec<_>>(), [0, 1, 2]);
    }
}
