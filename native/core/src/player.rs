//! Video playback through libmpv. The core owns the mpv handle; the UI only
//! gets a player to command and a renderer that draws into its OpenGL
//! framebuffer.
//!
//! The mpv core lives until both the player and its renderer are gone, so the
//! UI can drop the player on its main thread and the renderer later on its
//! render thread, in either order. mpv requires the render context to be freed
//! before the core; the shared `Arc` guarantees that.

use crate::lock;
use crate::mpv;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::{Arc, Mutex};

pub type WakeupCallback = unsafe extern "C" fn(ctx: *mut c_void);

struct Core(*mut mpv::Handle);

// libmpv's client API is thread-safe.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe { mpv::mpv_terminate_destroy(self.0) };
    }
}

struct Wakeup {
    callback: Option<WakeupCallback>,
    ctx: *mut c_void,
}

unsafe impl Send for Wakeup {}

/// Matches `pv_playback` in pixvitta.h.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playback {
    /// In seconds. Both are 0 until a loaded file starts playing, and the
    /// duration also while it isn't known.
    pub position: f64,
    pub duration: f64,
    /// The size the video is meant to be shown at. 0 until it starts.
    pub width: u32,
    pub height: u32,
    pub paused: bool,
    /// It stopped at its end.
    pub ended: bool,
    /// The file can't be played.
    pub failed: bool,
    /// It has sound, muted or not. False until it starts.
    pub has_sound: bool,
}

/// What mpv has reported.
#[derive(Default)]
struct Reported {
    playback: Playback,
    /// Whether mpv has begun opening the current file.
    opened: bool,
    /// Whether the current file has started playing. Until then `playback` can still
    /// be the previous file's. It can't be cleared instead: mpv only reports
    /// changes, so a file as long as the previous one gets no duration.
    started: bool,
}

pub struct Player {
    core: Arc<Core>,
    wakeup: Arc<Mutex<Wakeup>>,
    reported: Mutex<Reported>,
}

// Ids of the observed properties, returned with each change.
const POSITION: u64 = 1;
const DURATION: u64 = 2;
const PAUSED: u64 = 3;
const ENDED: u64 = 4;

pub struct Renderer {
    context: *mut mpv::RenderContext,
    // Kept alive until the render context is freed in `drop`.
    #[allow(dead_code)]
    core: Arc<Core>,
    #[allow(dead_code)]
    wakeup: Arc<Mutex<Wakeup>>,
    // The GPU's render node, which mpv's VA-API decoder uses but doesn't own.
    #[allow(dead_code)]
    render_node: Option<std::fs::File>,
}

// Options that this libmpv doesn't know are skipped. `config=no` keeps the
// user's mpv.conf and scripts out of the viewer.
const OPTIONS: &[(&CStr, &CStr)] = &[
    (c"config", c"no"),
    (c"load-scripts", c"no"),
    (c"terminal", c"no"),
    (c"input-default-bindings", c"no"),
    (c"osc", c"no"),
    (c"vo", c"libmpv"),
    (c"hwdec", c"auto-safe"),
    (c"idle", c"yes"),
    (c"keep-open", c"yes"),
    // The UI gives the video a framebuffer of its shape. On whole pixels that
    // is never exact, which mpv would make up for with a black line.
    (c"keepaspect", c"no"),
    (c"loop-file", c"inf"),
];

impl Player {
    pub fn new() -> Option<Player> {
        unsafe {
            let handle = mpv::mpv_create();
            if handle.is_null() {
                return None;
            }
            let core = Arc::new(Core(handle));
            for (name, value) in OPTIONS {
                mpv::mpv_set_option_string(handle, name.as_ptr(), value.as_ptr());
            }
            if mpv::mpv_initialize(handle) < 0 {
                return None;
            }
            for (id, name, format) in [
                (POSITION, c"time-pos", mpv::FORMAT_DOUBLE),
                (DURATION, c"duration", mpv::FORMAT_DOUBLE),
                (PAUSED, c"pause", mpv::FORMAT_FLAG),
                (ENDED, c"eof-reached", mpv::FORMAT_FLAG),
            ] {
                if mpv::mpv_observe_property(handle, id, name.as_ptr(), format) < 0 {
                    return None;
                }
            }
            let wakeup = Arc::new(Mutex::new(Wakeup {
                callback: None,
                ctx: ptr::null_mut(),
            }));
            // The pointer stays valid because whichever of the player and the
            // renderer drops the mpv core last still holds this Arc then.
            mpv::mpv_set_wakeup_callback(handle, Some(on_wakeup), Arc::as_ptr(&wakeup) as *mut c_void);
            Some(Player {
                core,
                wakeup,
                reported: Mutex::new(Reported::default()),
            })
        }
    }

    /// Also calls a new callback once. mpv wakes a client up only once until
    /// its events are read, so a wake-up from before the callback was set
    /// would otherwise be the last.
    pub fn set_wakeup(&self, callback: Option<WakeupCallback>, ctx: *mut c_void) {
        let mut wakeup = lock(&self.wakeup);
        wakeup.callback = callback;
        wakeup.ctx = ctx;
        if let Some(callback) = callback {
            unsafe { callback(ctx) };
        }
    }

    pub fn load(&self, path: &CStr, paused: bool) -> bool {
        self.leave_file();
        self.pause(paused) && self.command(&[c"loadfile", path, c"replace"])
    }

    pub fn stop(&self) -> bool {
        self.leave_file();
        self.command(&[c"stop"])
    }

    /// Call it before a command that ends the current file.
    fn leave_file(&self) {
        // Takes in the file's own start first, if it is still waiting.
        self.playback();
        let mut reported = lock(&self.reported);
        reported.opened = false;
        reported.started = false;
        reported.playback.ended = false;
        reported.playback.failed = false;
    }

    /// Playing a video that is at its end starts it again.
    pub fn set_paused(&self, paused: bool) -> bool {
        let Playback { position, duration, ended, .. } = self.playback();
        // mpv doesn't report the end after a paused seek to it.
        let at_end = ended || (duration > 0.0 && position > duration - 0.05);
        if !paused && at_end && !self.seek(0.0) {
            return false;
        }
        self.pause(paused)
    }

    fn pause(&self, paused: bool) -> bool {
        // Takes in what mpv has already reported, so it can't undo this.
        self.playback();
        let done = self.set(c"pause", if paused { c"yes" } else { c"no" });
        if done {
            lock(&self.reported).playback.paused = paused;
        }
        done
    }

    /// Whether a video starts again at its end, or stops there.
    pub fn set_looping(&self, looping: bool) -> bool {
        // mpv's default, "weak", joins the sound of one round to the next.
        // Without a next one, it keeps mpv from reporting the end after a
        // paused seek to it.
        self.set(c"loop-file", if looping { c"inf" } else { c"no" })
            && self.set(c"gapless-audio", if looping { c"weak" } else { c"no" })
    }

    /// Where playback is now. Call it after a wake-up: it takes in what mpv
    /// has reported since the last call. It asks mpv itself only for a new
    /// video's size and whether it has sound, when that video starts.
    pub fn playback(&self) -> Playback {
        let mut reported = lock(&self.reported);
        loop {
            // The event is valid until the next mpv_wait_event call, which
            // the lock keeps to one thread at a time.
            let event = unsafe { &*mpv::mpv_wait_event(self.core.0, 0.0) };
            match event.event_id {
                mpv::EVENT_NONE if reported.started => {
                    let playback = reported.playback;
                    // mpv stays at the start of the last frame.
                    let position = if playback.ended { playback.duration } else { playback.position };
                    return Playback { position, ..playback };
                }
                mpv::EVENT_NONE => {
                    let Playback { paused, failed, .. } = reported.playback;
                    return Playback { paused, failed, ..Playback::default() };
                }
                mpv::EVENT_START_FILE => reported.opened = true,
                mpv::EVENT_END_FILE => {
                    let end = unsafe { &*(event.data as *const mpv::EventEndFile) };
                    if reported.opened && end.reason == mpv::END_FILE_REASON_ERROR {
                        reported.started = false;
                        reported.playback.failed = true;
                    }
                }
                // Before that, it is a seek finishing in the previous file.
                mpv::EVENT_PLAYBACK_RESTART if reported.opened && !reported.started => {
                    reported.started = true;
                    self.read_size(&mut reported.playback);
                    // The number of the track that plays.
                    reported.playback.has_sound = self.number(c"aid") > 0;
                }
                mpv::EVENT_VIDEO_RECONFIG if reported.started => self.read_size(&mut reported.playback),
                mpv::EVENT_PROPERTY_CHANGE => {
                    let property = unsafe { &*(event.data as *const mpv::EventProperty) };
                    let number = match property.format {
                        mpv::FORMAT_DOUBLE => unsafe { *(property.data as *const f64) }.max(0.0),
                        _ => 0.0,
                    };
                    let flag = property.format == mpv::FORMAT_FLAG && unsafe { *(property.data as *const c_int) } != 0;
                    match event.reply_userdata {
                        POSITION => reported.playback.position = number,
                        DURATION => reported.playback.duration = number,
                        PAUSED => reported.playback.paused = flag,
                        ENDED => reported.playback.ended = flag,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    /// Asked for rather than observed: mpv reports changes, so a video the
    /// size of the previous one would get none, and one of another size
    /// would first be shown in the shape of the previous one.
    fn read_size(&self, playback: &mut Playback) {
        let side = |name| u32::try_from(self.number(name)).unwrap_or(0);
        let (width, height) = (side(c"video-out-params/dw"), side(c"video-out-params/dh"));
        // mpv turns the picture as it draws it.
        let turned = self.number(c"video-out-params/rotate") % 180 == 90;
        (playback.width, playback.height) = if turned { (height, width) } else { (width, height) };
    }

    /// 0 if the property has no value.
    fn number(&self, name: &CStr) -> i64 {
        let mut value = 0i64;
        let data = (&mut value as *mut i64).cast();
        unsafe { mpv::mpv_get_property(self.core.0, name.as_ptr(), mpv::FORMAT_INT64, data) };
        value
    }

    /// Moves to `position` seconds, exactly rather than to a keyframe. mpv
    /// skips seeks it falls behind on, so a drag can send one per movement.
    /// `playback` gives the new position at once: mpv can take a while to
    /// report it, and wakes the UI up before that.
    pub fn seek(&self, position: f64) -> bool {
        // mpv counts a negative time from the end.
        let position = if position < 0.0 { 0.0 } else { position };
        // Takes in what mpv has already reported, so it can't undo this.
        let duration = self.playback().duration;
        if !self.seek_command(position, c"absolute+exact") {
            return false;
        }
        // Without a duration there may be no file, and nowhere to move.
        if duration > 0.0 {
            let mut reported = lock(&self.reported);
            reported.playback.position = position.min(duration);
            // The seek leaves the end, if it was there, which mpv also takes a
            // while to report.
            reported.playback.ended = false;
        }
        true
    }

    /// Moves by `seconds`, back if negative, stopping at the start. Seeks
    /// sent in quick succession add up.
    pub fn seek_by(&self, seconds: f64) -> bool {
        self.seek_command(seconds, c"relative+exact")
    }

    fn seek_command(&self, seconds: f64, flags: &CStr) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let seconds = CString::new(format!("{seconds:.6}")).unwrap();
        self.command_async(&[c"seek", &seconds, flags])
    }

    /// `volume` goes from 0 to 1. mpv follows a cubic curve, so equal steps
    /// sound about equal. It stays set for the files loaded later, as muting
    /// does.
    pub fn set_volume(&self, volume: f64) -> bool {
        if !volume.is_finite() {
            return false;
        }
        let percent = CString::new(format!("{:.3}", volume.clamp(0.0, 1.0) * 100.0)).unwrap();
        self.set(c"volume", &percent)
    }

    pub fn set_muted(&self, muted: bool) -> bool {
        self.set(c"mute", if muted { c"yes" } else { c"no" })
    }

    fn set(&self, name: &CStr, value: &CStr) -> bool {
        unsafe { mpv::mpv_set_property_string(self.core.0, name.as_ptr(), value.as_ptr()) >= 0 }
    }

    fn command(&self, args: &[&CStr]) -> bool {
        let mut pointers = argument_pointers(args);
        unsafe { mpv::mpv_command(self.core.0, pointers.as_mut_ptr()) >= 0 }
    }

    /// Queues a command without waiting for mpv to run it. Returns whether it
    /// was queued, not whether it worked.
    fn command_async(&self, args: &[&CStr]) -> bool {
        let mut pointers = argument_pointers(args);
        unsafe { mpv::mpv_command_async(self.core.0, 0, pointers.as_mut_ptr()) >= 0 }
    }

    /// Must run on the UI's render thread with its OpenGL context current.
    ///
    /// Hardware decoding: on Linux, when that context is EGL (Qt uses EGL on
    /// Wayland, GLX on X11), mpv gets the render node of its GPU, so VA-API
    /// frames reach OpenGL without a copy. Under GLX, VA-API copies frames
    /// back through the CPU (`vaapi-copy`). NVDEC needs nothing passed in,
    /// and its frames stay on the GPU under either.
    pub fn create_renderer(&self, get_proc_address: mpv::GetProcAddress, ctx: *mut c_void) -> Option<Renderer> {
        let mut init = mpv::OpenGlInitParams {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: ctx,
        };
        let mut params = vec![
            mpv::RenderParam {
                kind: mpv::PARAM_API_TYPE,
                data: mpv::RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            },
            mpv::RenderParam {
                kind: mpv::PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init as *mut mpv::OpenGlInitParams).cast(),
            },
        ];
        #[cfg(target_os = "linux")]
        let render_node = crate::render_node::open_current();
        #[cfg(not(target_os = "linux"))]
        let render_node: Option<std::fs::File> = None;
        let mut drm = mpv::DrmParamsV2 {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            atomic_request_ptr: ptr::null_mut(),
            render_fd: render_node.as_ref().map_or(-1, std::os::fd::AsRawFd::as_raw_fd),
        };
        if render_node.is_some() {
            params.push(mpv::RenderParam {
                kind: mpv::PARAM_DRM_DISPLAY_V2,
                data: (&mut drm as *mut mpv::DrmParamsV2).cast(),
            });
        }
        params.push(mpv::RenderParam {
            kind: mpv::PARAM_INVALID,
            data: ptr::null_mut(),
        });
        let mut context = ptr::null_mut();
        unsafe {
            if mpv::mpv_render_context_create(&mut context, self.core.0, params.as_mut_ptr()) < 0 || context.is_null() {
                return None;
            }
            // mpv calls this from its own threads when a frame is ready. It is
            // the same wake-up as for playback changes. The pointer stays
            // valid because the renderer holds the Arc until the render
            // context is freed.
            let wakeup = Arc::as_ptr(&self.wakeup) as *mut c_void;
            mpv::mpv_render_context_set_update_callback(context, Some(on_wakeup), wakeup);
        }
        Some(Renderer {
            context,
            core: Arc::clone(&self.core),
            wakeup: Arc::clone(&self.wakeup),
            render_node,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // After this returns, no wake-up reaches the UI, even if the renderer
        // outlives the player.
        self.set_wakeup(None, ptr::null_mut());
        self.stop();
    }
}

/// mpv takes a command as a null-terminated array of strings.
fn argument_pointers(args: &[&CStr]) -> Vec<*const c_char> {
    args.iter().map(|arg| arg.as_ptr()).chain([ptr::null()]).collect()
}

/// The core's one wake-up callback, called from mpv's threads. It carries no
/// data; the UI redraws and asks for the playback state.
unsafe extern "C" fn on_wakeup(ctx: *mut c_void) {
    let wakeup = &*(ctx as *const Mutex<Wakeup>);
    let wakeup = lock(wakeup);
    if let Some(callback) = wakeup.callback {
        callback(wakeup.ctx);
    }
}

impl Renderer {
    /// Draws the current frame into `fbo` (0 is the default framebuffer).
    /// Must run on the render thread with the OpenGL context current.
    pub fn render(&self, fbo: c_int, width: c_int, height: c_int, flip_y: bool) -> bool {
        let mut target = mpv::OpenGlFbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip: c_int = flip_y.into();
        let mut params = [
            mpv::RenderParam {
                kind: mpv::PARAM_OPENGL_FBO,
                data: (&mut target as *mut mpv::OpenGlFbo).cast(),
            },
            mpv::RenderParam {
                kind: mpv::PARAM_FLIP_Y,
                data: (&mut flip as *mut c_int).cast(),
            },
            mpv::RenderParam {
                kind: mpv::PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        unsafe {
            mpv::mpv_render_context_update(self.context);
            mpv::mpv_render_context_render(self.context, params.as_mut_ptr()) >= 0
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // Runs before the fields drop, so the mpv core outlives its render
        // context, as libmpv requires.
        unsafe { mpv::mpv_render_context_free(self.context) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    unsafe extern "C" fn wake(ctx: *mut c_void) {
        let _ = (*(ctx as *const Sender<()>)).send(());
    }

    fn property(player: &Player, name: &CStr) -> String {
        extern "C" {
            fn mpv_get_property_string(handle: *mut mpv::Handle, name: *const c_char) -> *mut c_char;
            fn mpv_free(data: *mut c_void);
        }
        unsafe {
            let value = mpv_get_property_string(player.core.0, name.as_ptr());
            assert!(!value.is_null(), "{name:?} has no value");
            let text = CStr::from_ptr(value).to_str().unwrap().to_string();
            mpv_free(value.cast());
            text
        }
    }

    /// A player as a UI sets it up, but with no picture, and no sound on the
    /// machine running the tests. `sender` hears of each wake-up.
    fn silent_player(sender: &Sender<()>) -> Player {
        let player = Player::new().unwrap();
        assert!(player.set(c"vo", c"null") && player.set(c"ao", c"null"));
        player.set_wakeup(Some(wake), sender as *const Sender<()> as *mut c_void);
        player
    }

    /// Follows wake-ups, as a UI does, until playback is as expected. The
    /// timeout means mpv went quiet.
    fn wait_for(player: &Player, wakeups: &Receiver<()>, expected: impl Fn(Playback) -> bool) {
        loop {
            let playback = player.playback();
            if expected(playback) {
                return;
            }
            if wakeups.recv_timeout(Duration::from_secs(20)).is_err() {
                panic!("still at {playback:?}");
            }
        }
    }

    /// 2 seconds at 10 frames a second.
    const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/samples/video/h264.mp4");

    /// Loads the sample, paused.
    fn load_sample(player: &Player, wakeups: &Receiver<()>) {
        assert!(player.load(&CString::new(SAMPLE).unwrap(), true));
        wait_for(player, wakeups, |playback| near(playback.duration, 2.0));
    }

    fn near(value: f64, expected: f64) -> bool {
        (value - expected).abs() < 0.05
    }

    #[test]
    fn reports_and_moves_the_position() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        assert_eq!(player.playback(), Playback::default());
        load_sample(&player, &wakeups);

        assert!(player.seek(1.5));
        assert_eq!(player.playback().position, 1.5);
        // These start from where mpv really is, so they check that too.
        assert!(player.seek_by(-0.5) && player.seek_by(-0.5));
        wait_for(&player, &wakeups, |playback| near(playback.position, 0.5));
        // Before the start is the start.
        assert!(player.seek_by(-5.0));
        wait_for(&player, &wakeups, |playback| near(playback.position, 0.0));
        // Past the end, while paused, is the last frame. mpv reports the end
        // itself, 2.0, until it has decoded that frame.
        assert!(player.seek_by(30.0));
        wait_for(&player, &wakeups, |playback| near(playback.position, 1.9));
        assert!(!player.seek(f64::NAN));

        // Another file starts from its beginning, and has its duration even
        // when that is the same as the last one's.
        load_sample(&player, &wakeups);
        assert!(near(player.playback().position, 0.0));

        assert!(player.stop());
        let nothing = Playback { paused: true, ..Playback::default() };
        assert_eq!(player.playback(), nothing);
        // With no file there is nowhere to move.
        assert!(player.seek(1.0));
        assert_eq!(player.playback(), nothing);
    }

    #[test]
    fn a_video_that_does_not_loop_stops_at_its_end_and_plays_again() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        assert!(player.set_looping(false));
        load_sample(&player, &wakeups);
        assert!(player.playback().paused);
        assert!(player.seek(1.8) && player.set_paused(false));
        wait_for(&player, &wakeups, |playback| playback.ended && playback.paused);
        assert_eq!(player.playback().position, player.playback().duration);
        assert!(player.set_paused(false));
        wait_for(&player, &wakeups, |playback| !playback.ended && !playback.paused && playback.position > 0.2);
        assert!(player.playback().position < 1.5);
    }

    #[test]
    fn a_seek_from_the_end_of_a_video_shows_at_once() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        assert!(player.set_looping(false));
        load_sample(&player, &wakeups);
        assert!(player.seek(1.8) && player.set_paused(false));
        wait_for(&player, &wakeups, |playback| playback.ended && playback.paused);
        assert!(player.seek(1.5));
        let Playback { position, ended, .. } = player.playback();
        assert_eq!((position, ended), (1.5, false));
        // It plays on from there, not from the beginning, and ends again.
        assert!(player.set_paused(false));
        wait_for(&player, &wakeups, |playback| {
            assert!(playback.position > 1.4);
            playback.ended && playback.paused
        });
    }

    #[test]
    fn reports_a_file_it_cannot_play() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        assert!(player.load(c"/nowhere/missing.mp4", false));
        wait_for(&player, &wakeups, |playback| playback.failed);
        load_sample(&player, &wakeups);
        assert!(!player.playback().failed);
    }

    #[test]
    fn reports_the_size_of_a_video_as_it_starts() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        load_sample(&player, &wakeups);
        let Playback { width, height, .. } = player.playback();
        let frame = crate::video_frame::decode(std::path::Path::new(SAMPLE)).ok().unwrap();
        assert_eq!((width, height), (frame.width, frame.height));
    }

    #[test]
    fn reports_whether_a_video_has_sound() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        load_sample(&player, &wakeups);
        assert!(player.playback().has_sound);
        let silent = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/samples/video/h264.m4v");
        assert!(player.load(&CString::new(silent).unwrap(), true));
        wait_for(&player, &wakeups, |playback| playback.width > 0 && !playback.has_sound);
    }

    #[test]
    fn volume_and_mute_stay_when_a_file_loads() {
        let (sender, wakeups) = channel();
        let player = silent_player(&sender);
        assert!(player.set_volume(0.5) && player.set_muted(true));
        load_sample(&player, &wakeups);
        assert_eq!(property(&player, c"volume"), "50.000000");
        assert_eq!(property(&player, c"mute"), "yes");
        // Out of range is the nearest end.
        assert!(player.set_volume(7.0) && player.set_muted(false));
        assert_eq!(property(&player, c"volume"), "100.000000");
        assert_eq!(property(&player, c"mute"), "no");
        assert!(!player.set_volume(f64::NAN));
    }
}
