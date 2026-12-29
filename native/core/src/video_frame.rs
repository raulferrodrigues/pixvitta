//! The first frame of a video as a picture, for thumbnails and for the
//! videos of the continuous view that aren't playing. A libmpv of its own
//! decodes it in software, so it needs no window and no GPU.

use crate::image::{Decoded, DecodeError};
use crate::mpv::{self, param, Core};
use image::{DynamicImage, RgbaImage};
use std::ffi::{c_int, c_void, CStr};
use std::path::Path;
use std::ptr;
use std::thread::Thread;
use std::time::{Duration, Instant};

const OPTIONS: &[(&CStr, &CStr)] = &[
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

/// Dropped before the core it was created from.
struct Context(*mut mpv::RenderContext);

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { mpv::mpv_render_context_free(self.0) };
    }
}

/// The first frame at the size it is displayed at. libmpv needs LC_NUMERIC
/// set to "C", as for a player.
pub fn decode(path: &Path) -> Result<Decoded, DecodeError> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| DecodeError::Io)?;
    unsafe {
        // Outlives what calls `wake` with it.
        let waiting = std::thread::current();
        let waiting_ptr = (&raw const waiting).cast_mut().cast();
        let core = Core::new(OPTIONS).ok_or(DecodeError::Decode)?;
        mpv::mpv_set_wakeup_callback(core.0, Some(wake), waiting_ptr);
        let mut params = [
            param(mpv::PARAM_API_TYPE, mpv::RENDER_API_TYPE_SW.as_ptr() as *mut c_void),
            param(mpv::PARAM_INVALID, ptr::null_mut()),
        ];
        let mut context = ptr::null_mut();
        if mpv::mpv_render_context_create(&mut context, core.0, params.as_mut_ptr()) < 0 {
            return Err(DecodeError::Decode);
        }
        let context = Context(context);
        mpv::mpv_render_context_set_update_callback(context.0, Some(wake), waiting_ptr);
        let mut load = [c"loadfile".as_ptr(), path.as_ptr(), ptr::null()];
        if mpv::mpv_command(core.0, load.as_mut_ptr()) < 0 {
            return Err(DecodeError::Decode);
        }
        wait_for_frame(&core, &context)?;

        let number = |name: &CStr| {
            let mut value = 0i64;
            let data = (&mut value as *mut i64).cast();
            let status = mpv::mpv_get_property(core.0, name.as_ptr(), mpv::FORMAT_INT64, data);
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

/// For mpv to call from its own threads.
unsafe extern "C" fn wake(waiting: *mut c_void) {
    (*waiting.cast::<Thread>()).unpark();
}

/// Until mpv, which is paused, has the first frame to show. Its core stands
/// still, and answers nothing, until the frame is taken or 200 ms are over.
/// So it is taken at once, without drawing it, and can be drawn afterwards.
unsafe fn wait_for_frame(core: &Core, context: &Context) -> Result<(), DecodeError> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if mpv::mpv_render_context_update(context.0) & mpv::RENDER_UPDATE_FRAME != 0 {
            let (mut skip, mut block): (c_int, c_int) = (1, 0);
            let mut params = [
                param(mpv::PARAM_SKIP_RENDERING, (&raw mut skip).cast()),
                param(mpv::PARAM_BLOCK_FOR_TARGET_TIME, (&raw mut block).cast()),
                param(mpv::PARAM_INVALID, ptr::null_mut()),
            ];
            mpv::mpv_render_context_render(context.0, params.as_mut_ptr());
        }
        match (*mpv::mpv_wait_event(core.0, 0.0)).event_id {
            mpv::EVENT_PLAYBACK_RESTART => return Ok(()),
            mpv::EVENT_END_FILE => return Err(DecodeError::Unsupported),
            mpv::EVENT_NONE if Instant::now() >= deadline => return Err(DecodeError::Decode),
            mpv::EVENT_NONE => std::thread::park_timeout(deadline.saturating_duration_since(Instant::now())),
            _ => {}
        }
    }
}
