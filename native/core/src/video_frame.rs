//! The first frame of a video as a picture, for thumbnails and for the
//! videos of the continuous view that aren't playing. A libmpv of its own
//! decodes it in software, so it needs no window and no GPU.

use crate::image::{Decoded, DecodeError};
use crate::mpv;
use image::{DynamicImage, RgbaImage};
use std::ffi::{c_int, c_void, CStr};
use std::path::Path;
use std::ptr;
use std::time::{Duration, Instant};

const OPTIONS: &[(&CStr, &CStr)] = &[
    (c"config", c"no"),
    (c"load-scripts", c"no"),
    (c"terminal", c"no"),
    (c"osc", c"no"),
    (c"vo", c"libmpv"),
    (c"aid", c"no"),
    (c"sid", c"no"),
    (c"hwdec", c"no"),
    (c"pause", c"yes"),
    // The software renderer can't turn the picture, so `decode` does.
    (c"video-rotate", c"no"),
    (c"vd-lavc-threads", c"2"),
];

/// A file that takes longer than this has no picture as far as the viewer
/// is concerned.
const TIMEOUT: Duration = Duration::from_secs(20);

struct Handle(*mut mpv::Handle);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { mpv::mpv_terminate_destroy(self.0) };
    }
}

/// Dropped before the handle it was created from.
struct Context(*mut mpv::RenderContext);

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { mpv::mpv_render_context_free(self.0) };
    }
}

fn param(kind: c_int, data: *mut c_void) -> mpv::RenderParam {
    mpv::RenderParam { kind, data }
}

/// The first frame at the size it is displayed at. libmpv needs LC_NUMERIC
/// set to "C", as for a player.
pub fn decode(path: &Path) -> Result<Decoded, DecodeError> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| DecodeError::Io)?;
    unsafe {
        let handle = Handle(mpv::mpv_create());
        if handle.0.is_null() {
            return Err(DecodeError::Decode);
        }
        for (name, value) in OPTIONS {
            mpv::mpv_set_option_string(handle.0, name.as_ptr(), value.as_ptr());
        }
        if mpv::mpv_initialize(handle.0) < 0 {
            return Err(DecodeError::Decode);
        }
        let mut params = [
            param(mpv::PARAM_API_TYPE, mpv::RENDER_API_TYPE_SW.as_ptr() as *mut c_void),
            param(mpv::PARAM_INVALID, ptr::null_mut()),
        ];
        let mut context = ptr::null_mut();
        if mpv::mpv_render_context_create(&mut context, handle.0, params.as_mut_ptr()) < 0 {
            return Err(DecodeError::Decode);
        }
        let context = Context(context);
        let mut load = [c"loadfile".as_ptr(), path.as_ptr(), ptr::null()];
        if mpv::mpv_command(handle.0, load.as_mut_ptr()) < 0 {
            return Err(DecodeError::Decode);
        }
        wait_for_frame(&handle)?;

        let number = |name: &CStr| {
            let mut value = 0i64;
            let data = (&mut value as *mut i64).cast();
            let status = mpv::mpv_get_property(handle.0, name.as_ptr(), mpv::FORMAT_INT64, data);
            (status >= 0).then_some(value)
        };
        let side = |name| number(name).and_then(|side| u32::try_from(side).ok()).filter(|side| (1..=16384).contains(side));
        let (Some(width), Some(height)) = (side(c"dwidth"), side(c"dheight")) else {
            return Err(DecodeError::Unsupported);
        };
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let mut size = [width as c_int, height as c_int];
        let mut stride = width as usize * 4;
        let mut params = [
            param(mpv::PARAM_SW_SIZE, size.as_mut_ptr().cast()),
            param(mpv::PARAM_SW_FORMAT, c"rgb0".as_ptr() as *mut c_void),
            param(mpv::PARAM_SW_STRIDE, (&mut stride as *mut usize).cast()),
            param(mpv::PARAM_SW_POINTER, pixels.as_mut_ptr().cast()),
            param(mpv::PARAM_INVALID, ptr::null_mut()),
        ];
        mpv::mpv_render_context_update(context.0);
        if mpv::mpv_render_context_render(context.0, params.as_mut_ptr()) < 0 {
            return Err(DecodeError::Decode);
        }
        // The fourth byte of rgb0 is not defined.
        pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);

        let picture = RgbaImage::from_raw(width, height, pixels).ok_or(DecodeError::Decode)?;
        let picture = DynamicImage::from(picture);
        let picture = match number(c"current-tracks/video/demux-rotation").unwrap_or(0).rem_euclid(360) {
            90 => picture.rotate90(),
            180 => picture.rotate180(),
            270 => picture.rotate270(),
            _ => picture,
        };
        Ok(Decoded { width: picture.width(), height: picture.height(), rgba: picture.into_rgba8().into_raw() })
    }
}

/// Until mpv, which is paused, has the first frame to show.
unsafe fn wait_for_frame(handle: &Handle) -> Result<(), DecodeError> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match (*mpv::mpv_wait_event(handle.0, left.as_secs_f64())).event_id {
            mpv::EVENT_PLAYBACK_RESTART => return Ok(()),
            mpv::EVENT_END_FILE => return Err(DecodeError::Unsupported),
            mpv::EVENT_NONE if Instant::now() >= deadline => return Err(DecodeError::Decode),
            _ => {}
        }
    }
}
