//! Hand-written bindings for the part of libmpv the core uses: the client
//! API and the render API, and the owner of an mpv core. libmpv itself is
//! built into the core from `vendor/` (`build_media.rs`).

use std::ffi::{c_char, c_int, c_void, CStr};

#[repr(C)]
pub struct Handle {
    private: [u8; 0],
}

/// Owns an mpv core.
pub struct Core(pub *mut Handle);

// libmpv's client API is thread-safe.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Core {
    /// A running core with these options. libmpv's own defaults already keep
    /// the user's mpv.conf out of the viewer.
    pub fn new(options: &[(&CStr, &CStr)]) -> Option<Core> {
        unsafe {
            let core = Core(mpv_create());
            if core.0.is_null() {
                return None;
            }
            for (name, value) in options {
                mpv_set_option_string(core.0, name.as_ptr(), value.as_ptr());
            }
            (mpv_initialize(core.0) >= 0).then_some(core)
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe { mpv_terminate_destroy(self.0) };
    }
}

#[repr(C)]
pub struct RenderContext {
    private: [u8; 0],
}

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

pub fn param(kind: c_int, data: *mut c_void) -> RenderParam {
    RenderParam { kind, data }
}

pub type GetProcAddress = unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char) -> *mut c_void;

#[repr(C)]
pub struct OpenGlInitParams {
    pub get_proc_address: Option<GetProcAddress>,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub struct OpenGlFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

/// For `PARAM_DRM_DISPLAY_V2`. Only `render_fd` matters to the render
/// API; the rest describe a display mpv would drive itself.
#[repr(C)]
pub struct DrmParamsV2 {
    pub fd: c_int,
    pub crtc_id: c_int,
    pub connector_id: c_int,
    pub atomic_request_ptr: *mut *mut c_void,
    pub render_fd: c_int,
}

#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    /// For a property change, the id given to `mpv_observe_property`.
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

/// The `data` of an `EVENT_PROPERTY_CHANGE`. `format` is `FORMAT_NONE` and
/// `data` null while the property has no value.
#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

/// The start of the `data` of an `EVENT_END_FILE`.
#[repr(C)]
pub struct EventEndFile {
    pub reason: c_int,
    pub error: c_int,
}

pub const END_FILE_REASON_ERROR: c_int = 4;

/// An int. Unless it is 0, drawing waits for the time the frame is due.
pub const PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
/// An int. If it is 1, the new frame is taken but not drawn.
pub const PARAM_SKIP_RENDERING: c_int = 13;
/// Set by `mpv_render_context_update` when there is a new frame to draw.
pub const RENDER_UPDATE_FRAME: u64 = 1;

pub const EVENT_NONE: c_int = 0;
/// A file is about to be opened. Looping doesn't send it again.
pub const EVENT_START_FILE: c_int = 6;
pub const EVENT_END_FILE: c_int = 7;
/// The size or format of the video has changed.
pub const EVENT_VIDEO_RECONFIG: c_int = 17;
/// Playback has started, or continues after a seek.
pub const EVENT_PLAYBACK_RESTART: c_int = 21;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_INT64: c_int = 4;
pub const FORMAT_DOUBLE: c_int = 5;

pub const PARAM_INVALID: c_int = 0;
pub const PARAM_API_TYPE: c_int = 1;
pub const PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const PARAM_OPENGL_FBO: c_int = 3;
pub const PARAM_FLIP_Y: c_int = 4;
pub const PARAM_DRM_DISPLAY_V2: c_int = 16;
pub const PARAM_SW_SIZE: c_int = 17;
pub const PARAM_SW_FORMAT: c_int = 18;
pub const PARAM_SW_STRIDE: c_int = 19;
pub const PARAM_SW_POINTER: c_int = 20;

pub const RENDER_API_TYPE_OPENGL: &CStr = c"opengl";
pub const RENDER_API_TYPE_SW: &CStr = c"sw";

extern "C" {
    pub fn mpv_create() -> *mut Handle;
    pub fn mpv_initialize(handle: *mut Handle) -> c_int;
    pub fn mpv_terminate_destroy(handle: *mut Handle);
    pub fn mpv_set_option_string(handle: *mut Handle, name: *const c_char, data: *const c_char) -> c_int;
    pub fn mpv_set_property_string(handle: *mut Handle, name: *const c_char, data: *const c_char) -> c_int;
    pub fn mpv_get_property(handle: *mut Handle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    pub fn mpv_command(handle: *mut Handle, args: *mut *const c_char) -> c_int;
    pub fn mpv_command_async(handle: *mut Handle, reply_userdata: u64, args: *mut *const c_char) -> c_int;
    pub fn mpv_observe_property(handle: *mut Handle, id: u64, name: *const c_char, format: c_int) -> c_int;
    pub fn mpv_wait_event(handle: *mut Handle, timeout: f64) -> *mut Event;
    pub fn mpv_set_wakeup_callback(
        handle: *mut Handle,
        callback: Option<unsafe extern "C" fn(*mut c_void)>,
        callback_ctx: *mut c_void,
    );
    pub fn mpv_render_context_create(
        out: *mut *mut RenderContext,
        handle: *mut Handle,
        params: *mut RenderParam,
    ) -> c_int;
    pub fn mpv_render_context_set_update_callback(
        ctx: *mut RenderContext,
        callback: Option<unsafe extern "C" fn(*mut c_void)>,
        callback_ctx: *mut c_void,
    );
    pub fn mpv_render_context_update(ctx: *mut RenderContext) -> u64;
    pub fn mpv_render_context_render(ctx: *mut RenderContext, params: *mut RenderParam) -> c_int;
    pub fn mpv_render_context_free(ctx: *mut RenderContext);
}
