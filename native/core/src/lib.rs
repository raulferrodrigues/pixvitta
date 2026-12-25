//! Pixvitta core. Everything here is reached through the C API declared in
//! `include/pixvitta.h`; keep the two in sync.
//!
//! The API follows libmpv's two rules:
//! - The core owns every buffer it hands out, and the caller gives it back
//!   with the matching release call.
//! - The core never calls into the UI from its own threads, except for
//!   wake-up callbacks (`pv_wakeup_fn`).

// Safety contracts for the exported functions are in pixvitta.h.
#![allow(clippy::missing_safety_doc)]

mod apng;
mod av1;
mod collection;
mod downloads;
mod electron;
mod folder;
mod heif;
mod image;
mod jxl;
mod library;
mod mpv;
mod player;
mod recents;
#[cfg(target_os = "linux")]
mod render_node;
mod scroll;
mod sniff;
mod svg;
mod thumbnail;
mod video_frame;
mod view;
pub mod web;

use std::ffi::{c_char, c_int, c_void, CStr};
use std::os::unix::ffi::OsStrExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, MutexGuard};
use web::service::{Callback, Part};

pub const PV_OK: c_int = 0;
pub const PV_ERROR_INVALID_ARGUMENT: c_int = -1;
pub const PV_ERROR_IO: c_int = -2;
pub const PV_ERROR_UNSUPPORTED: c_int = -3;
pub const PV_ERROR_DECODE: c_int = -4;
pub const PV_ERROR_MPV: c_int = -5;
pub const PV_ERROR_NOT_FOUND: c_int = -6;
pub const PV_ERROR_INVALID_LOCATION: c_int = -7;
pub const PV_ERROR_UNSUPPORTED_LOCATION: c_int = -8;
pub const PV_ERROR_RATE_LIMITED: c_int = -9;
pub const PV_ERROR_UNAVAILABLE: c_int = -10;
pub const PV_ERROR_INVALID_RESPONSE: c_int = -11;
pub const PV_ERROR_NO_MEDIA: c_int = -12;
pub const PV_ERROR_CANCELLED: c_int = -13;
pub const PV_ERROR_HALTED: c_int = -14;
pub const PV_ERROR_BUSY: c_int = -15;
pub const PV_ERROR_SIGN_IN_REQUIRED: c_int = -16;
pub const PV_ERROR_LOCKED: c_int = -17;
pub const PV_ERROR_ALREADY_THERE: c_int = -18;
pub const PV_PENDING: c_int = 1;

#[no_mangle]
pub extern "C" fn pv_error_string(code: c_int) -> *const c_char {
    let message: &'static CStr = match code {
        PV_OK => c"success",
        PV_ERROR_INVALID_ARGUMENT => c"invalid argument",
        PV_ERROR_IO => c"could not read the file or folder",
        PV_ERROR_UNSUPPORTED => c"unsupported format",
        PV_ERROR_DECODE => c"could not decode the file",
        PV_ERROR_MPV => c"libmpv error",
        PV_ERROR_NOT_FOUND => c"not found",
        PV_ERROR_INVALID_LOCATION => c"not a complete address",
        PV_ERROR_UNSUPPORTED_LOCATION => c"no provider for the address",
        PV_ERROR_RATE_LIMITED => c"the site asked for fewer requests",
        PV_ERROR_UNAVAILABLE => c"could not reach the site",
        PV_ERROR_INVALID_RESPONSE => c"unexpected answer from the site",
        PV_ERROR_NO_MEDIA => c"no images or videos there",
        PV_ERROR_CANCELLED => c"no longer needed",
        PV_ERROR_HALTED => c"requests are halted until the app restarts",
        PV_ERROR_BUSY => c"another running app uses the web",
        PV_ERROR_SIGN_IN_REQUIRED => c"the site needs an account",
        PV_ERROR_LOCKED => c"the cookies need a password from the keyring",
        PV_ERROR_ALREADY_THERE => c"the source is already in the collection",
        PV_PENDING => c"not there yet",
        _ => c"unknown error",
    };
    message.as_ptr()
}

/// Runs the body of a call that opens or decodes a file. A panic in it, from
/// a decoder on a malformed file, becomes PV_ERROR_DECODE instead of
/// unwinding into C.
fn catching_panics(call: impl FnOnce() -> c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or(PV_ERROR_DECODE)
}

/// Locks a mutex, also when a thread panicked while it held it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn web_error(error: &web::Error) -> c_int {
    use web::ErrorKind::*;
    match error.kind {
        InvalidLocation => PV_ERROR_INVALID_LOCATION,
        UnsupportedLocation => PV_ERROR_UNSUPPORTED_LOCATION,
        NotFound => PV_ERROR_NOT_FOUND,
        RateLimited => PV_ERROR_RATE_LIMITED,
        Unavailable => PV_ERROR_UNAVAILABLE,
        InvalidResponse => PV_ERROR_INVALID_RESPONSE,
        NoMedia => PV_ERROR_NO_MEDIA,
        Cancelled => PV_ERROR_CANCELLED,
        Halted => PV_ERROR_HALTED,
        Busy => PV_ERROR_BUSY,
        SignInRequired => PV_ERROR_SIGN_IN_REQUIRED,
    }
}

fn callback_from(callback: Option<player::WakeupCallback>, ctx: *mut c_void) -> Option<Callback> {
    callback.map(|call| Callback { call, ctx })
}

unsafe fn path_from<'a>(path: *const c_char) -> Option<&'a Path> {
    if path.is_null() {
        return None;
    }
    Some(Path::new(std::ffi::OsStr::from_bytes(CStr::from_ptr(path).to_bytes())))
}

// Library

pub struct PvLibrary(library::Library);

/// Matches `pv_settings` in pixvitta.h, where enums are ints: a value from C
/// need not be one of an enum's.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvSettings {
    file_order: c_int,
    layout: c_int,
    media_size: c_int,
    view_mode: c_int,
    reverse_file_order: bool,
    include_hidden: bool,
    wrap_navigation: bool,
    auto_hide_controls: bool,
    glow_effects: bool,
    video_controls: bool,
    video_autoplay: bool,
    video_loop: bool,
    video_muted: bool,
    video_volume: f64,
    interface_zoom: c_int,
}

/// The value a C int stands for, if it is one of `values`.
fn value_from<T: Copy>(number: c_int, values: &[(T, c_int)]) -> Option<T> {
    values.iter().find(|(_, value)| *value == number).map(|(value, _)| *value)
}

fn media_size_from(number: c_int) -> Option<view::MediaSize> {
    use view::MediaSize::*;
    value_from(number, &[NativeOrSmaller, FitWindow].map(|value| (value, value as c_int)))
}

impl PvSettings {
    fn from(settings: library::Settings) -> PvSettings {
        PvSettings {
            file_order: settings.file_order as c_int,
            layout: settings.layout as c_int,
            media_size: settings.media_size as c_int,
            view_mode: settings.view_mode as c_int,
            reverse_file_order: settings.reverse_file_order,
            include_hidden: settings.include_hidden,
            wrap_navigation: settings.wrap_navigation,
            auto_hide_controls: settings.auto_hide_controls,
            glow_effects: settings.glow_effects,
            video_controls: settings.video_controls,
            video_autoplay: settings.video_autoplay,
            video_loop: settings.video_loop,
            video_muted: settings.video_muted,
            video_volume: settings.video_volume,
            interface_zoom: settings.interface_zoom,
        }
    }

    fn settings(&self) -> Option<library::Settings> {
        use folder::Order::*;
        let orders = [Name, Kind, LastOpened, DateAdded, Modified, Created, Size, Random];
        let layouts = [library::Layout::Classic, library::Layout::Immersive];
        let modes = [library::ViewMode::Single, library::ViewMode::Continuous];
        Some(library::Settings {
            file_order: value_from(self.file_order, &orders.map(|value| (value, value as c_int)))?,
            layout: value_from(self.layout, &layouts.map(|value| (value, value as c_int)))?,
            media_size: media_size_from(self.media_size)?,
            view_mode: value_from(self.view_mode, &modes.map(|value| (value, value as c_int)))?,
            reverse_file_order: self.reverse_file_order,
            include_hidden: self.include_hidden,
            wrap_navigation: self.wrap_navigation,
            auto_hide_controls: self.auto_hide_controls,
            glow_effects: self.glow_effects,
            video_controls: self.video_controls,
            video_autoplay: self.video_autoplay,
            video_loop: self.video_loop,
            video_muted: self.video_muted,
            video_volume: self.video_volume,
            interface_zoom: self.interface_zoom,
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_open(
    config_directory: *const c_char,
    web_cache_directory: *const c_char,
    web_lock_file: *const c_char,
    electron_directory: *const c_char,
) -> *mut PvLibrary {
    let library = library::Library::open(
        path_from(config_directory),
        path_from(web_cache_directory),
        path_from(web_lock_file),
        path_from(electron_directory),
    );
    Box::into_raw(Box::new(PvLibrary(library)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_close(library: *mut PvLibrary) {
    if !library.is_null() {
        drop(Box::from_raw(library));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_save(library: *mut PvLibrary) -> c_int {
    library
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |library| if library.0.save().is_ok() { PV_OK } else { PV_ERROR_IO })
}

/// `out` gets the defaults if there is no library.
#[no_mangle]
pub unsafe extern "C" fn pv_library_settings(library: *const PvLibrary, out: *mut PvSettings) {
    if !out.is_null() {
        *out = PvSettings::from(library.as_ref().map(|library| library.0.settings()).unwrap_or_default());
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_change_settings(library: *mut PvLibrary, settings: *const PvSettings) -> c_int {
    let settings = settings.as_ref().and_then(PvSettings::settings);
    let (Some(library), Some(settings)) = (library.as_ref(), settings) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    library.0.change_settings(settings);
    PV_OK
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_load(
    library: *const PvLibrary,
    path: *const c_char,
    out: *mut *mut PvCollection,
) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let (Some(library), Some(path)) = (library.as_ref(), path_from(path)) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| loaded(library.0.load(path), out))
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_reload(
    library: *const PvLibrary,
    collection: *const PvCollection,
    index: usize,
    only_folders: bool,
    out: *mut *mut PvCollection,
) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let (Some(library), Some(collection)) = (library.as_ref(), collection.as_ref()) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| loaded(library.0.reload(&collection.0, index, only_folders), out))
}

unsafe fn loaded(result: Result<collection::Collection, library::LoadError>, out: *mut *mut PvCollection) -> c_int {
    match result {
        Ok(collection) => {
            *out = Box::into_raw(Box::new(PvCollection(collection)));
            PV_OK
        }
        Err(error) => {
            if let library::LoadError::Web(error) = &error {
                eprintln!("Pixvitta: {error}");
            }
            load_error(&error)
        }
    }
}

fn load_error(error: &library::LoadError) -> c_int {
    use folder::OpenError;
    match error {
        library::LoadError::Folder(OpenError::NotFound) => PV_ERROR_NOT_FOUND,
        library::LoadError::Folder(OpenError::Io) => PV_ERROR_IO,
        library::LoadError::Folder(OpenError::Unsupported) => PV_ERROR_UNSUPPORTED,
        library::LoadError::Web(error) => web_error(error),
        library::LoadError::AlreadyThere => PV_ERROR_ALREADY_THERE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_add(
    library: *const PvLibrary,
    collection: *const PvCollection,
    index: usize,
    location: *const c_char,
    out: *mut *mut PvCollection,
) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let (Some(library), Some(collection), Some(location)) = (library.as_ref(), collection.as_ref(), path_from(location)) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| loaded(library.0.add(&collection.0, index, location), out))
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_load_mix(library: *const PvLibrary, mix: u64, out: *mut *mut PvCollection) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let Some(library) = library.as_ref() else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| loaded(library.0.load_mix(mix), out))
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_set_wakeup_callback(
    library: *mut PvLibrary,
    callback: Option<player::WakeupCallback>,
    ctx: *mut c_void,
) {
    if let Some(library) = library.as_ref() {
        library.0.notice.set(callback_from(callback, ctx));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_rate_limited(library: *const PvLibrary) -> bool {
    library.as_ref().is_some_and(|library| library.0.limited())
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_halt(library: *mut PvLibrary) {
    if let Some(library) = library.as_ref() {
        library.0.halt();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_signed_in(library: *const PvLibrary) -> bool {
    library.as_ref().is_some_and(|library| library.0.account.signed_in())
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_sign_in(
    library: *mut PvLibrary,
    member_id: *const c_char,
    pass_hash: *const c_char,
) -> c_int {
    if member_id.is_null() || pass_hash.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    let text = |text| CStr::from_ptr(text).to_str().unwrap_or_default();
    match library.as_ref() {
        Some(library) if library.0.account.sign_in(text(member_id), text(pass_hash)).is_ok() => PV_OK,
        _ => PV_ERROR_INVALID_ARGUMENT,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_sign_out(library: *mut PvLibrary) {
    if let Some(library) = library.as_ref() {
        library.0.account.sign_out();
    }
}

#[cfg(target_os = "linux")]
pub struct PvBrowsers(Vec<web::browsers::Browser>);

#[cfg(target_os = "linux")]
#[no_mangle]
pub extern "C" fn pv_browsers_find() -> *mut PvBrowsers {
    Box::into_raw(Box::new(PvBrowsers(web::browsers::find())))
}

#[cfg(target_os = "linux")]
#[no_mangle]
pub unsafe extern "C" fn pv_browsers_count(browsers: *const PvBrowsers) -> usize {
    browsers.as_ref().map_or(0, |browsers| browsers.0.len())
}

#[cfg(target_os = "linux")]
#[no_mangle]
pub unsafe extern "C" fn pv_browsers_name(browsers: *const PvBrowsers, index: usize) -> *const c_char {
    let browser = browsers.as_ref().and_then(|browsers| browsers.0.get(index));
    browser.map_or(ptr::null(), |browser| browser.name.as_ptr())
}

#[cfg(target_os = "linux")]
#[no_mangle]
pub unsafe extern "C" fn pv_library_sign_in_from(
    library: *mut PvLibrary,
    browsers: *const PvBrowsers,
    index: usize,
    passwords: *const *const c_char,
    password_count: usize,
) -> c_int {
    use web::browsers::ImportError;
    let browser = browsers.as_ref().and_then(|browsers| browsers.0.get(index));
    let (Some(library), Some(browser)) = (library.as_ref(), browser) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    let passwords = if passwords.is_null() { &[] } else { std::slice::from_raw_parts(passwords, password_count) };
    let passwords: Vec<_> = passwords.iter().map(|password| CStr::from_ptr(*password).to_bytes()).collect();
    catching_panics(|| match browser.account(&passwords) {
        Ok((member_id, pass_hash)) => match library.0.account.sign_in(&member_id, &pass_hash) {
            Ok(()) => PV_OK,
            Err(_) => PV_ERROR_NOT_FOUND,
        },
        Err(ImportError::NotSignedIn) => PV_ERROR_NOT_FOUND,
        Err(ImportError::Locked) => PV_ERROR_LOCKED,
        Err(ImportError::Unreadable) => PV_ERROR_IO,
    })
}

#[cfg(target_os = "linux")]
#[no_mangle]
pub unsafe extern "C" fn pv_browsers_release(browsers: *mut PvBrowsers) {
    if !browsers.is_null() {
        drop(Box::from_raw(browsers));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_show(library: *mut PvLibrary, collection: *const PvCollection) {
    if let (Some(library), Some(collection)) = (library.as_ref(), collection.as_ref()) {
        library.0.show(&collection.0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_recent_count(library: *const PvLibrary) -> usize {
    library.as_ref().map_or(0, |library| library.0.recents(|recents| recents.entries().len()))
}

/// Matches `pv_recent` in pixvitta.h.
#[repr(C)]
pub struct PvRecent {
    title: *const c_char,
    location: *const c_char,
    web: bool,
    mix: u64,
    source_count: usize,
    sources: *const c_char,
    pinned: bool,
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_recent(library: *const PvLibrary, index: usize, out: *mut PvRecent) -> c_int {
    let (Some(library), false) = (library.as_ref(), out.is_null()) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    let recent = library.0.recents(|recents| match recents.entries().get(index)? {
        recents::Entry::Source(source) => Some(PvRecent {
            title: source.title.as_ptr(),
            location: source.location.as_ptr(),
            web: source.web,
            mix: 0,
            source_count: 1,
            sources: ptr::null(),
            pinned: false,
        }),
        recents::Entry::Mix(mix) => Some(PvRecent {
            title: mix.title.as_ptr(),
            location: ptr::null(),
            web: false,
            mix: mix.id,
            source_count: mix.sources.len(),
            sources: mix.sources_text.as_ptr(),
            pinned: mix.pinned(),
        }),
    });
    match recent {
        Some(recent) => {
            *out = recent;
            PV_OK
        }
        None => PV_ERROR_NOT_FOUND,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_forget_recent(library: *mut PvLibrary, index: usize) {
    if let Some(library) = library.as_ref() {
        library.0.change_recents(|recents| recents.forget(index));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_pin_mix(library: *mut PvLibrary, mix: u64, pinned: bool) {
    if let Some(library) = library.as_ref() {
        library.0.change_recents(|recents| recents.pin(mix, pinned));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_rename_mix(library: *mut PvLibrary, mix: u64, name: *const c_char) {
    if let (Some(library), false) = (library.as_ref(), name.is_null()) {
        let name = CStr::from_ptr(name).to_string_lossy();
        library.0.change_recents(|recents| recents.rename(mix, &name));
    }
}

// Collections

pub struct PvCollection(collection::Collection);

#[no_mangle]
pub unsafe extern "C" fn pv_collection_location(collection: *const PvCollection) -> *const c_char {
    collection.as_ref().and_then(|collection| collection.0.only()).map_or(ptr::null(), |source| source.location.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_title(collection: *const PvCollection) -> *const c_char {
    collection.as_ref().map_or(ptr::null(), |collection| collection.0.title.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_origin(collection: *const PvCollection) -> *const c_char {
    let source = collection.as_ref().and_then(|collection| collection.0.only());
    source.and_then(|source| source.origin.as_deref()).map_or(ptr::null(), CStr::as_ptr)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_can_sort(collection: *const PvCollection) -> bool {
    collection.as_ref().is_some_and(|collection| collection.0.can_sort())
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_mix(collection: *const PvCollection) -> u64 {
    collection.as_ref().and_then(|collection| collection.0.mix).unwrap_or(0)
}

/// Matches `pv_source` in pixvitta.h.
#[repr(C)]
pub struct PvSource {
    title: *const c_char,
    location: *const c_char,
    web: bool,
    origin: *const c_char,
    count: usize,
    error: c_int,
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_source_count(collection: *const PvCollection) -> usize {
    collection.as_ref().map_or(0, |collection| collection.0.members.len())
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_source(collection: *const PvCollection, source: usize, out: *mut PvSource) -> c_int {
    let member = collection.as_ref().and_then(|collection| collection.0.members.get(source));
    let (Some(member), false) = (member, out.is_null()) else {
        return PV_ERROR_NOT_FOUND;
    };
    *out = PvSource {
        title: member.source.title.as_ptr(),
        location: member.source.location.as_ptr(),
        web: member.source.location.to_str().is_ok_and(web::source::is_web_location),
        origin: member.source.origin.as_ref().map_or(ptr::null(), |origin| origin.as_ptr()),
        count: member.source.count(),
        error: member.error.as_ref().map_or(PV_OK, load_error),
    };
    PV_OK
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_source_of(collection: *const PvCollection, index: usize) -> usize {
    collection.as_ref().and_then(|collection| collection.0.place(index)).map_or(0, |(member, _)| member)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_without(
    collection: *const PvCollection,
    source: usize,
    index: usize,
) -> *mut PvCollection {
    match collection.as_ref() {
        Some(collection) if collection.0.members.len() > 1 && source < collection.0.members.len() => {
            Box::into_raw(Box::new(PvCollection(collection.0.without(source, index))))
        }
        _ => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_count(collection: *const PvCollection) -> usize {
    collection.as_ref().map_or(0, |collection| collection.0.count())
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_selected(collection: *const PvCollection) -> usize {
    collection.as_ref().map_or(0, |collection| collection.0.selected)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_id(collection: *const PvCollection, index: usize) -> u64 {
    collection.as_ref().and_then(|collection| collection.0.id(index)).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_find(collection: *const PvCollection, id: u64) -> isize {
    collection.as_ref().and_then(|collection| collection.0.find(id)).map_or(-1, |index| index as isize)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_find_same(
    collection: *const PvCollection,
    before: *const PvCollection,
    index: usize,
) -> isize {
    let same = collection.as_ref().zip(before.as_ref()).and_then(|(new, old)| new.0.find_same(&old.0, index));
    same.map_or(-1, |index| index as isize)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_name(collection: *const PvCollection, index: usize) -> *const c_char {
    collection.as_ref().and_then(|collection| collection.0.name(index)).map_or(ptr::null(), CStr::as_ptr)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_path(collection: *const PvCollection, index: usize) -> *const c_char {
    collection.as_ref().and_then(|collection| collection.0.path(index)).map_or(ptr::null(), CStr::as_ptr)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_kind(collection: *const PvCollection, index: usize) -> c_int {
    collection.as_ref().and_then(|collection| collection.0.kind(index)).map_or(0, |kind| kind as c_int)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_listed_kind(collection: *const PvCollection, index: usize) -> c_int {
    collection.as_ref().and_then(|collection| collection.0.listed_kind(index)).map_or(0, |kind| kind as c_int)
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_select(collection: *const PvCollection, index: usize) {
    if let Some(collection) = collection.as_ref() {
        collection.0.select(index);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_replace(
    collection: *const PvCollection,
    before: *const PvCollection,
    index: usize,
) {
    match (collection.as_ref(), before.as_ref()) {
        (Some(collection), Some(before)) => collection.0.replace(&before.0, index),
        (Some(collection), None) => collection.0.select(index),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_collection_release(collection: *mut PvCollection) {
    if !collection.is_null() {
        drop(Box::from_raw(collection));
    }
}

// Downloads

#[no_mangle]
pub unsafe extern "C" fn pv_collection_can_download_all(collection: *const PvCollection) -> bool {
    collection.as_ref().is_some_and(|collection| collection.0.can_download_all())
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_download(
    library: *mut PvLibrary,
    collection: *const PvCollection,
    index: usize,
    directory: *const c_char,
) -> bool {
    let (Some(library), Some(collection), Some(directory)) =
        (library.as_ref(), collection.as_ref(), path_from(directory))
    else {
        return false;
    };
    library.0.downloads.start(&collection.0, index, directory)
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_download_all(
    library: *mut PvLibrary,
    collection: *const PvCollection,
    directory: *const c_char,
) -> bool {
    let (Some(library), Some(collection), Some(directory)) =
        (library.as_ref(), collection.as_ref(), path_from(directory))
    else {
        return false;
    };
    library.0.downloads.start_all(&collection.0, directory)
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_downloading_all(library: *const PvLibrary) -> bool {
    library.as_ref().is_some_and(|library| library.0.downloads.whole_collection())
}

pub struct PvDownloads {
    rows: Vec<downloads::Row>,
    items: PvCollection,
}

#[no_mangle]
pub unsafe extern "C" fn pv_library_downloads(library: *const PvLibrary) -> *mut PvDownloads {
    library.as_ref().map_or(ptr::null_mut(), |library| {
        let (rows, items) = library.0.downloads.list();
        Box::into_raw(Box::new(PvDownloads { rows, items: PvCollection(items) }))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pv_downloads_items(downloads: *const PvDownloads) -> *const PvCollection {
    downloads.as_ref().map_or(ptr::null(), |downloads| &downloads.items)
}

#[no_mangle]
pub unsafe extern "C" fn pv_downloads_id(downloads: *const PvDownloads, index: usize) -> u64 {
    downloads.as_ref().and_then(|downloads| downloads.rows.get(index)).map_or(0, |row| row.id)
}

#[no_mangle]
pub unsafe extern "C" fn pv_downloads_state(downloads: *const PvDownloads, index: usize) -> c_int {
    downloads.as_ref().and_then(|downloads| downloads.rows.get(index)).map_or(0, |row| row.state as c_int)
}

#[no_mangle]
pub unsafe extern "C" fn pv_downloads_release(downloads: *mut PvDownloads) {
    if !downloads.is_null() {
        drop(Box::from_raw(downloads));
    }
}

// Item files

pub struct PvFetch(collection::ItemFile);

#[no_mangle]
pub unsafe extern "C" fn pv_fetch_start(
    collection: *const PvCollection,
    index: usize,
    part: c_int,
    done: Option<player::WakeupCallback>,
    ctx: *mut c_void,
) -> *mut PvFetch {
    let part = value_from(part, &[(Part::Media, 0), (Part::Thumbnail, 1), (Part::Link, 2), (Part::Copy, 3)]);
    let file = collection.as_ref().zip(part).and_then(|(collection, part)| {
        collection.0.fetch(index, part, callback_from(done, ctx))
    });
    file.map_or(ptr::null_mut(), |file| Box::into_raw(Box::new(PvFetch(file))))
}

#[no_mangle]
pub unsafe extern "C" fn pv_fetch_status(fetch: *const PvFetch) -> c_int {
    match fetch.as_ref().map(|fetch| fetch.0.path()) {
        None => PV_ERROR_INVALID_ARGUMENT,
        Some(None) => PV_PENDING,
        Some(Some(Ok(_))) => PV_OK,
        Some(Some(Err(error))) => web_error(&error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_fetch_path(fetch: *const PvFetch) -> *const c_char {
    let path = fetch.as_ref().and_then(|fetch| fetch.0.path()).and_then(Result::ok);
    path.map_or(ptr::null(), CStr::as_ptr)
}

#[no_mangle]
pub unsafe extern "C" fn pv_fetch_named_path(fetch: *const PvFetch) -> *const c_char {
    fetch.as_ref().and_then(|fetch| fetch.0.named_path()).map_or(ptr::null(), CStr::as_ptr)
}

#[no_mangle]
pub unsafe extern "C" fn pv_fetch_release(fetch: *mut PvFetch) {
    if !fetch.is_null() {
        drop(Box::from_raw(fetch));
    }
}

// Images

/// The layout is part of the C API (`pv_image` in pixvitta.h). The pixel
/// vector stays behind the public fields so release can free it.
#[repr(C)]
pub struct PvImage {
    width: u32,
    height: u32,
    stride: u32,
    pixels: *const u8,
    storage: Vec<u8>,
}

#[no_mangle]
pub unsafe extern "C" fn pv_image_decode(path: *const c_char, out: *mut *mut PvImage) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let Some(path) = path_from(path) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| decoded(image::decode(path), out))
}

fn image_from(decoded: image::Decoded) -> *mut PvImage {
    let mut result = Box::new(PvImage {
        width: decoded.width,
        height: decoded.height,
        stride: decoded.width * 4,
        pixels: ptr::null(),
        storage: decoded.rgba,
    });
    result.pixels = result.storage.as_ptr();
    Box::into_raw(result)
}

fn decode_error(error: image::DecodeError) -> c_int {
    match error {
        image::DecodeError::Io => PV_ERROR_IO,
        image::DecodeError::Unsupported => PV_ERROR_UNSUPPORTED,
        image::DecodeError::Decode => PV_ERROR_DECODE,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_image_release(image: *mut PvImage) {
    if !image.is_null() {
        drop(Box::from_raw(image));
    }
}

/// Hands out a decoded picture, or says why there is none.
unsafe fn decoded(result: Result<image::Decoded, image::DecodeError>, out: *mut *mut PvImage) -> c_int {
    match result {
        Ok(decoded) => {
            *out = image_from(decoded);
            PV_OK
        }
        Err(error) => decode_error(error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_video_first_frame(path: *const c_char, out: *mut *mut PvImage) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let Some(path) = path_from(path) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| decoded(video_frame::decode(path), out))
}

// Thumbnails

pub struct PvThumbnailer(thumbnail::Thumbnailer);

/// Matches `pv_thumbnail` in pixvitta.h.
#[repr(C)]
pub struct PvThumbnail {
    image: *mut PvImage,
    source_width: u32,
    source_height: u32,
}

#[no_mangle]
pub unsafe extern "C" fn pv_thumbnailer_create(cache_directory: *const c_char) -> *mut PvThumbnailer {
    Box::into_raw(Box::new(PvThumbnailer(thumbnail::Thumbnailer::new(path_from(cache_directory)))))
}

#[no_mangle]
pub unsafe extern "C" fn pv_thumbnailer_release(thumbnailer: *mut PvThumbnailer) {
    if !thumbnailer.is_null() {
        drop(Box::from_raw(thumbnailer));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_thumbnailer_load(
    thumbnailer: *const PvThumbnailer,
    fetch: *const PvFetch,
    only_cached: bool,
    out: *mut PvThumbnail,
) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = PvThumbnail { image: ptr::null_mut(), source_width: 0, source_height: 0 };
    let (Some(thumbnailer), Some(fetch)) = (thumbnailer.as_ref(), fetch.as_ref()) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| {
        let thumbnail = match fetch.0.thumbnail(&thumbnailer.0, only_cached) {
            Ok(Some(thumbnail)) => thumbnail,
            Ok(None) => return PV_ERROR_NOT_FOUND,
            Err(error) => return decode_error(error),
        };
        *out = PvThumbnail {
            source_width: thumbnail.width,
            source_height: thumbnail.height,
            image: image_from(thumbnail.picture),
        };
        PV_OK
    })
}

// Animations

pub struct PvAnimation {
    animation: image::Animation,
    /// Set when decoding a frame panicked; the decoder may be half updated,
    /// so it is never used again.
    broken: bool,
}

#[no_mangle]
pub unsafe extern "C" fn pv_animation_open(path: *const c_char, out: *mut *mut PvAnimation) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let Some(path) = path_from(path) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    catching_panics(|| match image::Animation::open(path) {
        Ok(animation) => {
            *out = Box::into_raw(Box::new(PvAnimation { animation, broken: false }));
            PV_OK
        }
        Err(error) => decode_error(error),
    })
}

#[no_mangle]
pub unsafe extern "C" fn pv_animation_next_frame(
    animation: *mut PvAnimation,
    out: *mut *mut PvImage,
    duration_ms: *mut u32,
) -> c_int {
    if out.is_null() || duration_ms.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    *duration_ms = 0;
    let Some(animation) = animation.as_mut() else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    if animation.broken {
        return PV_ERROR_DECODE;
    }
    // Stays set only if next_frame panics.
    animation.broken = true;
    catching_panics(|| {
        let frame = animation.animation.next_frame();
        animation.broken = false;
        match frame {
            Ok((decoded, duration)) => {
                *out = image_from(decoded);
                *duration_ms = duration;
                PV_OK
            }
            Err(error) => decode_error(error),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn pv_animation_release(animation: *mut PvAnimation) {
    if !animation.is_null() {
        drop(Box::from_raw(animation));
    }
}

// View

/// Matches `pv_view` in pixvitta.h.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvView {
    width: f64,
    height: f64,
    media_size: c_int,
}

impl PvView {
    fn view(&self) -> view::View {
        let media_size = media_size_from(self.media_size).unwrap_or_default();
        view::View { width: self.width, height: self.height, media_size }
    }
}

#[no_mangle]
pub extern "C" fn pv_view_fit(content: view::Size, view: PvView) -> view::Rect {
    view::fit(content, view.view())
}

#[no_mangle]
pub extern "C" fn pv_view_zoomed(content: view::Size, view: PvView, zoom: view::Zoom) -> view::Rect {
    view::zoomed(content, view.view(), zoom)
}

#[no_mangle]
pub extern "C" fn pv_view_zoom_by(
    content: view::Size,
    view: PvView,
    zoom: view::Zoom,
    factor: f64,
    x: f64,
    y: f64,
) -> view::Zoom {
    view::zoom_by(content, view.view(), zoom, factor, x, y)
}

#[no_mangle]
pub extern "C" fn pv_view_pan_by(
    content: view::Size,
    view: PvView,
    zoom: view::Zoom,
    dx: f64,
    dy: f64,
) -> view::Zoom {
    view::pan_by(content, view.view(), zoom, dx, dy)
}

#[no_mangle]
pub extern "C" fn pv_view_step_zoom(
    content: view::Size,
    view: PvView,
    zoom: view::Zoom,
    steps: c_int,
) -> view::Zoom {
    view::step_zoom(content, view.view(), zoom, steps)
}

#[no_mangle]
pub extern "C" fn pv_view_wheel_zoom_factor(notches: f64) -> f64 {
    view::wheel_zoom_factor(notches)
}

#[no_mangle]
pub extern "C" fn pv_view_touchpad_zoom_factor(pixels: f64) -> f64 {
    view::touchpad_zoom_factor(pixels)
}

// Continuous scroll

pub struct PvScroll(scroll::Scroll);

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_create(collection: *const PvCollection) -> *mut PvScroll {
    let items = collection.as_ref().into_iter().flat_map(|collection| {
        let collection = &collection.0;
        (0..collection.count()).filter_map(|index| Some((collection.listed_kind(index)?, collection.size(index))))
    });
    Box::into_raw(Box::new(PvScroll(scroll::Scroll::new(items))))
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_release(scroll: *mut PvScroll) {
    if !scroll.is_null() {
        drop(Box::from_raw(scroll));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_set_view(scroll: *mut PvScroll, width: f64, column: f64, media_size: c_int) {
    if let Some(scroll) = scroll.as_mut() {
        scroll.0.set_view(width, column, media_size_from(media_size).unwrap_or_default());
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_set_item_size(scroll: *mut PvScroll, index: usize, size: view::Size) {
    if let Some(scroll) = scroll.as_mut() {
        scroll.0.set_item_size(index, size);
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_height(scroll: *const PvScroll) -> f64 {
    scroll.as_ref().map_or(0.0, |scroll| scroll.0.height())
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_item(scroll: *const PvScroll, index: usize) -> view::Rect {
    scroll
        .as_ref()
        .map_or(view::Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }, |scroll| scroll.0.item(index))
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_item_at(scroll: *const PvScroll, y: f64) -> usize {
    scroll.as_ref().map_or(0, |scroll| scroll.0.item_at(y))
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_hold(scroll: *const PvScroll, y: f64, height: f64, current: usize) -> scroll::Place {
    scroll.as_ref().map_or_else(scroll::Place::default, |scroll| scroll.0.hold(y, height, current))
}

#[no_mangle]
pub unsafe extern "C" fn pv_scroll_held(scroll: *const PvScroll, place: scroll::Place) -> f64 {
    scroll.as_ref().map_or(0.0, |scroll| scroll.0.held(place))
}

#[no_mangle]
pub extern "C" fn pv_scroll_step_column(column: f64, steps: c_int) -> f64 {
    scroll::step_column(column, steps)
}

#[no_mangle]
pub extern "C" fn pv_scroll_zoom_column(column: f64, factor: f64) -> f64 {
    scroll::zoom_column(column, factor)
}

// Video

pub struct PvPlayer(player::Player);
pub struct PvVideoRenderer(player::Renderer);

#[no_mangle]
pub unsafe extern "C" fn pv_player_create(out: *mut *mut PvPlayer) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    match player::Player::new() {
        Some(player) => {
            *out = Box::into_raw(Box::new(PvPlayer(player)));
            PV_OK
        }
        None => PV_ERROR_MPV,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_destroy(player: *mut PvPlayer) {
    if !player.is_null() {
        drop(Box::from_raw(player));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_set_wakeup_callback(
    player: *mut PvPlayer,
    callback: Option<player::WakeupCallback>,
    ctx: *mut c_void,
) {
    if let Some(player) = player.as_ref() {
        player.0.set_wakeup(callback, ctx);
    }
}

fn status(ok: bool) -> c_int {
    if ok {
        PV_OK
    } else {
        PV_ERROR_MPV
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_load(player: *mut PvPlayer, path: *const c_char, paused: bool) -> c_int {
    match (player.as_ref(), path.is_null()) {
        (Some(player), false) => status(player.0.load(CStr::from_ptr(path), paused)),
        _ => PV_ERROR_INVALID_ARGUMENT,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_stop(player: *mut PvPlayer) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.stop()))
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_set_paused(player: *mut PvPlayer, paused: bool) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.set_paused(paused)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_set_looping(player: *mut PvPlayer, looping: bool) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.set_looping(looping)))
}

/// `out` gets zeros if there is no player.
#[no_mangle]
pub unsafe extern "C" fn pv_player_playback(player: *mut PvPlayer, out: *mut player::Playback) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    let player = player.as_ref();
    *out = player.map(|player| player.0.playback()).unwrap_or_default();
    if player.is_some() {
        PV_OK
    } else {
        PV_ERROR_INVALID_ARGUMENT
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_seek(player: *mut PvPlayer, position: f64) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.seek(position)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_seek_by(player: *mut PvPlayer, seconds: f64) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.seek_by(seconds)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_set_volume(player: *mut PvPlayer, volume: f64) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.set_volume(volume)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_player_set_muted(player: *mut PvPlayer, muted: bool) -> c_int {
    player
        .as_ref()
        .map_or(PV_ERROR_INVALID_ARGUMENT, |player| status(player.0.set_muted(muted)))
}

#[no_mangle]
pub unsafe extern "C" fn pv_video_renderer_create(
    player: *mut PvPlayer,
    get_proc_address: Option<mpv::GetProcAddress>,
    get_proc_address_ctx: *mut c_void,
    out: *mut *mut PvVideoRenderer,
) -> c_int {
    if out.is_null() {
        return PV_ERROR_INVALID_ARGUMENT;
    }
    *out = ptr::null_mut();
    let (Some(player), Some(get_proc_address)) = (player.as_ref(), get_proc_address) else {
        return PV_ERROR_INVALID_ARGUMENT;
    };
    match player.0.create_renderer(get_proc_address, get_proc_address_ctx) {
        Some(renderer) => {
            *out = Box::into_raw(Box::new(PvVideoRenderer(renderer)));
            PV_OK
        }
        None => PV_ERROR_MPV,
    }
}

#[no_mangle]
pub unsafe extern "C" fn pv_video_renderer_render(
    renderer: *mut PvVideoRenderer,
    fbo: c_int,
    width: c_int,
    height: c_int,
    flip_y: bool,
) -> c_int {
    renderer.as_ref().map_or(PV_ERROR_INVALID_ARGUMENT, |renderer| {
        status(renderer.0.render(fbo, width, height, flip_y))
    })
}

#[no_mangle]
pub unsafe extern "C" fn pv_video_renderer_destroy(renderer: *mut PvVideoRenderer) {
    if !renderer.is_null() {
        drop(Box::from_raw(renderer));
    }
}
