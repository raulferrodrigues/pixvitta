//! Times making every thumbnail of a folder, as the filmstrip does, first
//! with nothing cached and then from the cache. Prints only counts and
//! timings by format, never a file's name. Reads the folder, and writes only
//! to a temporary folder it deletes.
//!
//!   cargo run --release --example thumbnails -- <folder> [--limit N] [--threads N]

use std::collections::BTreeMap;
use std::ffi::{c_int, CStr, CString};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pixvitta_core::{
    pv_collection_count, pv_collection_path, pv_collection_release, pv_fetch_release, pv_fetch_start, pv_image_release,
    pv_library_close, pv_library_load, pv_library_open, pv_thumbnailer_create, pv_thumbnailer_load,
    pv_thumbnailer_release, PvCollection, PvImage, PvThumbnail, PvThumbnailer, PV_OK,
};

extern "C" {
    fn mallopt(param: c_int, value: c_int) -> c_int;
    fn posix_fadvise(fd: c_int, offset: i64, len: i64, advice: c_int) -> c_int;
}

/// Leading fields of `pv_thumbnail` in pixvitta.h.
#[repr(C)]
struct ThumbnailView {
    image: *mut PvImage,
    width: u32,
    height: u32,
}

/// Only read, and the core takes calls from any thread.
struct Shared(*mut PvCollection, *mut PvThumbnailer);
unsafe impl Sync for Shared {}

struct Made {
    format: String,
    took: Duration,
    pixels: Option<u64>,
}

const FORMATS: &[&str] = &[
    "jpg", "png", "gif", "webp", "bmp", "tif", "tiff", "ico", "avif", "heic", "heif", "jxl", "svg", "mp4", "m4v",
    "mov", "webm", "mkv", "avi", "ogv",
];

fn format(path: &CStr) -> String {
    let path = Path::new(std::ffi::OsStr::from_bytes(path.to_bytes()));
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("jpeg") => "jpg".into(),
        Some(known) if FORMATS.contains(&known) => known.into(),
        _ => "other".into(),
    }
}

/// Drops a file from the system's cache, so it is read from the disk again.
/// ZFS keeps a cache of its own, which this doesn't reach.
fn evict(path: &CStr) {
    if let Ok(file) = File::open(Path::new(std::ffi::OsStr::from_bytes(path.to_bytes()))) {
        const DONTNEED: c_int = 4;
        unsafe { posix_fadvise(file.as_raw_fd(), 0, 0, DONTNEED) };
    }
}

fn peak_memory_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    line.and_then(|line| line.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) / 1024
}

fn run(name: &str, shared: &Shared, chosen: &[usize], threads: usize) {
    // Starts the peak over.
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let next = AtomicUsize::new(0);
    let made = Mutex::new(Vec::new());
    let started = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(&index) = chosen.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let begun = Instant::now();
                    // PV_PART_THUMBNAIL
                    let fetch = unsafe { pv_fetch_start(shared.0, index, 1, None, ptr::null_mut()) };
                    let mut out = ThumbnailView { image: ptr::null_mut(), width: 0, height: 0 };
                    let status =
                        unsafe { pv_thumbnailer_load(shared.1, fetch, false, (&raw mut out).cast::<PvThumbnail>()) };
                    let took = begun.elapsed();
                    unsafe {
                        pv_image_release(out.image);
                        pv_fetch_release(fetch);
                    }
                    let format = format(unsafe { CStr::from_ptr(pv_collection_path(shared.0, index)) });
                    let pixels = (status == PV_OK).then_some(u64::from(out.width) * u64::from(out.height));
                    made.lock().unwrap().push(Made { format, took, pixels });
                }
            });
        }
    });
    let total = started.elapsed().as_secs_f64();
    let made = made.into_inner().unwrap();
    println!(
        "\n{name}: {} files in {total:.2} s = {:.1} per second, peak memory {} MB",
        made.len(),
        made.len() as f64 / total,
        peak_memory_mb()
    );
    println!("  format  files failed  median ms   p95 ms   max ms  share of work  median MP");
    let work: f64 = made.iter().map(|made| made.took.as_secs_f64()).sum();
    let mut formats: BTreeMap<&str, Vec<&Made>> = BTreeMap::new();
    for one in &made {
        formats.entry(&one.format).or_default().push(one);
    }
    for (format, files) in formats {
        let mut times: Vec<f64> = files.iter().map(|made| made.took.as_secs_f64() * 1000.0).collect();
        times.sort_by(f64::total_cmp);
        let mut pixels: Vec<u64> = files.iter().filter_map(|made| made.pixels).collect();
        pixels.sort();
        println!(
            "  {format:6} {:6} {:6} {:10.1} {:8.1} {:8.1} {:13.1}% {:10.1}",
            files.len(),
            files.len() - pixels.len(),
            times[times.len() / 2],
            times[(times.len() * 95 / 100).min(times.len() - 1)],
            times[times.len() - 1],
            times.iter().sum::<f64>() / 10.0 / work,
            pixels.get(pixels.len() / 2).map_or(0.0, |&pixels| pixels as f64 / 1e6),
        );
    }
}

fn main() {
    let mut folder = None;
    let (mut limit, mut threads) = (usize::MAX, 8);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut number = || arguments.next().and_then(|value| value.parse().ok()).filter(|&value| value > 0).expect("a number");
        match argument.as_str() {
            "--limit" => limit = number(),
            // The app's own number (thumbnailMakers in imageitem.cpp) is at most 8.
            "--threads" => threads = number(),
            _ => folder = Some(argument),
        }
    }
    let folder = CString::new(folder.expect("usage: thumbnails <folder> [--limit N] [--threads N]")).unwrap();
    // As the app does in main.cpp: M_MMAP_THRESHOLD.
    unsafe { mallopt(-3, 1024 * 1024) };

    let scratch = std::env::temp_dir().join(format!("pixvitta-bench-{}", std::process::id()));
    let inside = |name: &str| CString::new(scratch.join(name).as_os_str().as_bytes()).unwrap();
    std::fs::create_dir(&scratch).unwrap();
    let mut collection = ptr::null_mut();
    unsafe {
        let library = pv_library_open(
            inside("config").as_ptr(),
            inside("web").as_ptr(),
            inside("web.lock").as_ptr(),
            inside("electron").as_ptr(),
        );
        let started = Instant::now();
        let status = pv_library_load(library, folder.as_ptr(), &mut collection);
        if status == PV_OK {
            let count = pv_collection_count(collection);
            println!("Listed {count} files in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
            // Spread over the folder, and the same ones every time.
            let wanted = count.min(limit);
            let chosen: Vec<usize> = (0..wanted).map(|at| at * count / wanted).collect();
            for &index in &chosen {
                evict(CStr::from_ptr(pv_collection_path(collection, index)));
            }
            let shared = Shared(collection, pv_thumbnailer_create(inside("thumbnails").as_ptr()));
            run("COLD, nothing cached", &shared, &chosen, threads);
            run("WARM, from the cache", &shared, &chosen, threads);
            pv_thumbnailer_release(shared.1);
            pv_collection_release(collection);
        } else {
            println!("Could not open the folder (error {status})");
        }
        pv_library_close(library);
    }
    let _ = std::fs::remove_dir_all(&scratch);
}
