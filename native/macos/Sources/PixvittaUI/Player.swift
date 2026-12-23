import AppKit
import CPixvitta
import Observation
import OpenGL.GL3

/// Plays one video at a time through the core. `view` shows it: transparent
/// until the video starts, then filled by it, so give it the video's shape.
@MainActor @Observable
final class Player {
    private(set) var file: MediaItem?
    /// In seconds. Both are 0 until the video starts. The position is only
    /// kept up while `positionShown`, in steps a seek bar can show, so that a
    /// video playing doesn't redraw the controls for every frame.
    private(set) var position = 0.0
    private(set) var duration = 0.0
    /// The size the video is meant to be shown at. Zero until it starts.
    private(set) var size = CGSize.zero
    private(set) var paused = true
    /// The file can't be had, or played.
    private(set) var failed = false
    /// The video hasn't started yet, and may still.
    var loading: Bool { file != nil && size == .zero && !failed }

    /// Set it while something on screen shows the position.
    @ObservationIgnored var positionShown = false {
        didSet { if positionShown, !oldValue { update() } }
    }
    @ObservationIgnored let view: NSView
    @ObservationIgnored private let handle: OpaquePointer?
    @ObservationIgnored private let picture: VideoPicture?
    @ObservationIgnored private var activity: NSObjectProtocol?
    @ObservationIgnored private lazy var nowPlaying = NowPlaying(player: self)
    @ObservationIgnored private var fetch: Fetch?
    /// How to start the file once it is there. Nil when it has been.
    @ObservationIgnored private var startsPaused: Bool?
    @ObservationIgnored private var volume = 0.0
    @ObservationIgnored private var muted = false

    init() {
        var player: OpaquePointer?
        let status = pv_player_create(&player)
        handle = player
        picture = player.flatMap(VideoPicture.init(player:))
        view = VideoView(picture)
        guard let player, let picture else {
            let reason = status == PV_OK ? "no OpenGL" : String(cString: pv_error_string(status))
            NSLog("Could not start the video player: %@", reason)
            return
        }
        picture.onWakeup = { [weak self] in self?.update() }
        // Runs on libmpv's threads, so it only passes the wake-up on.
        pv_player_set_wakeup_callback(player, { @Sendable context in
            Unmanaged<VideoPicture>.fromOpaque(context!).takeUnretainedValue().wake()
        }, Unmanaged.passUnretained(picture).toOpaque())
    }

    /// Call it before quitting; nothing may be played after.
    func shutDown() {
        guard let handle else { return }
        fetch = nil
        nowPlaying.follow(nil, paused: true, audible: false)
        pv_player_set_wakeup_callback(handle, nil, nil)
        picture?.shutDown()
        pv_player_destroy(handle)
    }

    func load(_ file: MediaItem?, paused: Bool) {
        guard file != self.file || failed else { return }
        guard let handle, let picture else {
            failed = file != nil
            return
        }
        self.file = file
        startsPaused = file == nil ? nil : paused
        fetch = file.map { Fetch($0, PV_PART_MEDIA) { [weak self] in self?.start() } }
        if fetch?.ready != true { pv_player_stop(handle) }
        start()
        picture.requestDisplay()
    }

    /// Starts the file if it has arrived and wasn't started yet.
    private func start() {
        if let handle, let fetch, fetch.ready, let paused = startsPaused {
            startsPaused = nil
            pv_player_load(handle, fetch.path, paused)
        }
        update()
    }

    func setPaused(_ paused: Bool) {
        guard let handle, file != nil else { return }
        if startsPaused != nil { startsPaused = paused } else { pv_player_set_paused(handle, paused) }
        update()
    }

    func seek(to position: Double) {
        guard let handle else { return }
        pv_player_seek(handle, position)
        update()
    }

    func seek(by seconds: Double) {
        guard let handle else { return }
        pv_player_seek_by(handle, seconds)
    }

    func setLooping(_ looping: Bool) { if let handle { pv_player_set_looping(handle, looping) } }
    func setVolume(_ volume: Double) {
        self.volume = volume
        if let handle { pv_player_set_volume(handle, volume) }
    }
    func setMuted(_ muted: Bool) {
        self.muted = muted
        if let handle { pv_player_set_muted(handle, muted) }
    }

    /// Takes in where playback is.
    private func update() {
        guard let handle else { return }
        var playback = pv_playback()
        guard pv_player_playback(handle, &playback) == PV_OK else { return }
        let size = CGSize(width: Double(playback.width), height: Double(playback.height))
        if size != self.size { self.size = size }
        let moved = abs(playback.position - position)
        if positionShown, moved > playback.duration / 500 || playback.paused && moved > 0 {
            position = playback.position
        }
        if playback.duration != duration { duration = playback.duration }
        let failed = playback.failed || fetch.map { !$0.pending && !$0.ready } ?? false
        if failed != self.failed { self.failed = failed }
        let paused = startsPaused ?? (playback.paused || file == nil)
        if paused != self.paused { self.paused = paused }
        picture?.blank.value = file == nil || size.width == 0
        keepDisplayAwake(!paused && size.width > 0 && view.window?.isMiniaturized != true)
        nowPlaying.follow(file == nil || failed ? nil : playback, paused: paused, audible: !muted && volume > 0)
    }

    private func keepDisplayAwake(_ awake: Bool) {
        if awake, activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(options: [.idleDisplaySleepDisabled, .userInitiated],
                                                             reason: "Playing a video")
        } else if !awake, let activity {
            ProcessInfo.processInfo.endActivity(activity)
            self.activity = nil
        }
    }
}

/// Holds the video's layer at the size of the view.
private final class VideoView: NSView {
    private let picture: VideoPicture?
    private let video: VideoLayer?

    init(_ picture: VideoPicture?) {
        self.picture = picture
        video = picture.map(VideoLayer.init(picture:))
        super.init(frame: .zero)
        wantsLayer = true
        if let video { layer?.addSublayer(video) }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    /// The stage handles the mouse.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        guard let video, video.frame != bounds else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        video.frame = bounds
        CATransaction.commit()
        picture?.requestDisplay()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        video?.contentsScale = window?.backingScaleFactor ?? 2
        picture?.requestDisplay()
    }
}

/// Where libmpv draws. The picture tells it when, on its own queue.
private final class VideoLayer: CAOpenGLLayer {
    private let picture: VideoPicture

    init(picture: VideoPicture) {
        self.picture = picture
        super.init()
        isOpaque = false
        isAsynchronous = false
        needsDisplayOnBoundsChange = false
        colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull(), "onOrderIn": NSNull()]
        picture.layer = self
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func copyCGLPixelFormat(forDisplayMask mask: UInt32) -> CGLPixelFormatObj {
        CGLRetainPixelFormat(picture.pixelFormat)
    }

    override func copyCGLContext(forPixelFormat pixelFormat: CGLPixelFormatObj) -> CGLContextObj {
        CGLRetainContext(picture.context)
    }

    override func draw(inCGLContext context: CGLContextObj, pixelFormat: CGLPixelFormatObj,
                       forLayerTime time: CFTimeInterval, displayTime: UnsafePointer<CVTimeStamp>?) {
        picture.draw()
    }
}

/// Draws the player's video with OpenGL, on a queue of its own: libmpv waits
/// for its frames to be drawn, so the main thread, which gives it commands,
/// must not be the one drawing.
private final class VideoPicture: @unchecked Sendable {
    /// Draws nothing of the video, for while the one asked for hasn't started.
    let blank = Flag()
    let pixelFormat: CGLPixelFormatObj
    let context: CGLContextObj
    /// Set once, before anything is drawn.
    weak var layer: VideoLayer?
    /// Called on the main thread after wake().
    @MainActor var onWakeup: (() -> Void)?

    private let queue = DispatchQueue(label: "video", qos: .userInteractive)
    private let requested = Flag()
    private let woken = Flag()
    /// The core's. Only used on the queue.
    private var renderer: OpaquePointer?

    init?(player: OpaquePointer) {
        let accelerated = [
            kCGLPFAAccelerated, kCGLPFAAllowOfflineRenderers, kCGLPFASupportsAutomaticGraphicsSwitching,
        ]
        var context: CGLContextObj?
        // Without a graphics card, as in a virtual machine, the CPU draws.
        guard let format = Self.pixelFormat(accelerated) ?? Self.pixelFormat([]),
              CGLCreateContext(format, nil, &context) == kCGLNoError, let context
        else { return nil }
        pixelFormat = format
        self.context = context
        blank.value = true
        CGLSetCurrentContext(context)
        let status = pv_video_renderer_create(player, { _, name in
            dlsym(UnsafeMutableRawPointer(bitPattern: -2), name)
        }, nil, &renderer)
        CGLSetCurrentContext(nil)
        if status != PV_OK {
            NSLog("Could not create the video renderer: %s", pv_error_string(status))
            return nil
        }
    }

    private static func pixelFormat(_ wanted: [CGLPixelFormatAttribute]) -> CGLPixelFormatObj? {
        let attributes = [
            kCGLPFAOpenGLProfile, CGLPixelFormatAttribute(kCGLOGLPVersion_3_2_Core.rawValue), kCGLPFADoubleBuffer,
        ] + wanted + [CGLPixelFormatAttribute(0)]
        var format: CGLPixelFormatObj?
        var count: GLint = 0
        return CGLChoosePixelFormat(attributes, &format, &count) == kCGLNoError ? format : nil
    }

    /// From any thread: there is a frame to draw, or playback has moved.
    func wake() {
        requestDisplay()
        guard !woken.value else { return }
        woken.value = true
        DispatchQueue.main.async {
            self.woken.value = false
            self.onWakeup?()
        }
    }

    /// From any thread. Requests made before it draws become one.
    func requestDisplay() {
        guard !requested.value else { return }
        requested.value = true
        queue.async {
            self.requested.value = false
            guard self.renderer != nil else { return }
            self.layer?.display()
            CATransaction.flush()
        }
    }

    func shutDown() {
        queue.sync {
            CGLSetCurrentContext(context)
            pv_video_renderer_destroy(renderer)
            renderer = nil
            CGLSetCurrentContext(nil)
        }
    }

    /// Draws the current frame, with the context current.
    func draw() {
        guard renderer != nil else { return }
        CGLLockContext(context)
        defer { CGLUnlockContext(context) }
        var framebuffer: GLint = 0
        var viewport = [GLint](repeating: 0, count: 4)
        glGetIntegerv(GLenum(GL_DRAW_FRAMEBUFFER_BINDING), &framebuffer)
        glGetIntegerv(GLenum(GL_VIEWPORT), &viewport)
        // Even a frame that must not be seen: libmpv waits for it.
        _ = pv_video_renderer_render(renderer, framebuffer, viewport[2], viewport[3], true)
        if blank.value {
            glBindFramebuffer(GLenum(GL_FRAMEBUFFER), GLuint(framebuffer))
            glClearColor(0, 0, 0, 0)
            glClear(GLbitfield(GL_COLOR_BUFFER_BIT))
        }
        glFlush()
    }
}
