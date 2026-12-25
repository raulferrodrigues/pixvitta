import AppKit
import CPixvitta

/// Shows a file fitted to the view: an image, which plays if it is animated,
/// or the first frame of a video, or only the thumbnail of either. Until a
/// file in a folder is decoded it shows the thumbnail, if there is one, at the
/// same size; one from the web shows as loading.
/// Frames are decoded on worker threads, one ahead of the one on screen. It
/// can be zoomed and panned; the core keeps both within their limits, and a
/// new source starts unzoomed.
@MainActor
final class PictureView: NSView {
    enum Status { case empty, loading, ready, failed }

    struct Source: Equatable {
        var file: MediaItem
        var isVideo = false
        /// Shows only the thumbnail, made if need be, at the size of the
        /// file's own picture. For a video that is about to play.
        var thumbnailOnly = false
    }

    var source: Source? {
        didSet { if source != oldValue { load() } }
    }
    /// The images likely to be shown next. They are decoded once the source
    /// is, and are then shown at once.
    var neighbours: [MediaItem] = [] {
        didSet { if neighbours != oldValue { updatePreloads() } }
    }
    var mediaSize = MediaSize.nativeOrSmaller {
        didSet { if mediaSize != oldValue { setZoom(pv_view_pan_by(content, area, zoom, 0, 0)) } }
    }
    /// What will cover the thumbnail of a video from the web isn't there yet.
    var waiting = false {
        didSet { if waiting != oldValue { updateLoading() } }
    }
    private(set) var status = Status.empty {
        didSet {
            guard status != oldValue else { return }
            updateLoading()
            onChange?(self)
        }
    }
    /// The size of the file's own picture, once known.
    private(set) var contentSize = CGSize.zero {
        didSet { if contentSize != oldValue { onChange?(self) } }
    }
    /// After `status` or `contentSize` changed.
    var onChange: ((PictureView) -> Void)?
    /// Zoomed in past the fit, so dragging and scrolling pan.
    var zoomed: Bool { zoom.scale > 1 }

    /// How long the previous picture stays while nothing of the new one is
    /// ready, so moving to a file that loads quickly doesn't flash.
    private static let staleSeconds = 0.12
    /// A decoded neighbour larger than this isn't kept: about 50 megapixels.
    private static let largestPreload = 200 * 1024 * 1024

    private let thumbnailer: Thumbnailer
    private let canvas = CALayer()
    /// Made when it is first needed.
    private var loading: LoadingView?
    private var reader: Reader?
    /// Readers of the neighbours, nil for one that is not worth keeping.
    private var preloads: [MediaItem: Reader?] = [:]
    private var staleTimer: Timer?
    private var frameTimer: Timer?
    /// The next frame of an animation.
    private var pending: Frame?
    /// The frame on screen has had its time.
    private var due = true
    private var zoom = pv_zoom(scale: 1, pan_x: 0, pan_y: 0)

    init(thumbnailer: Thumbnailer) {
        self.thumbnailer = thumbnailer
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        clipsToBounds = true
        // Smooth when scaled down a lot.
        canvas.minificationFilter = .trilinear
        canvas.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull()]
        layer?.addSublayer(canvas)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    /// The stage handles the mouse.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        setZoom(pv_view_pan_by(content, area, zoom, 0, 0))
        loading?.frame = bounds
    }

    private func updateLoading() {
        let item = source.flatMap { source in
            source.file.isFromWeb && (waiting || status == .loading && !source.thumbnailOnly) ? source.file : nil
        }
        if loading == nil, item != nil {
            let view = LoadingView(thumbnailer: thumbnailer)
            view.frame = bounds
            addSubview(view)
            loading = view
        }
        loading?.show(item)
    }

    /// Reads a file that failed again. After a refresh it may be there.
    func retry() { if status == .failed { load() } }

    /// Stops reading. Call it when the view is no longer used.
    func leave() {
        source = nil
        neighbours = []
        onChange = nil
    }

    // MARK: Zoom

    func stepZoom(_ steps: Int32) { setZoom(pv_view_step_zoom(content, area, zoom, steps)) }

    /// Keeps what is under `point` of the view in place.
    func zoom(by factor: Double, at point: CGPoint) {
        setZoom(pv_view_zoom_by(content, area, zoom, factor, point.x, point.y))
    }

    func pan(by delta: CGSize) { setZoom(pv_view_pan_by(content, area, zoom, delta.width, delta.height)) }

    func resetZoom() { setZoom(pv_zoom(scale: 1, pan_x: 0, pan_y: 0)) }

    private var content: pv_size { pv_size(width: contentSize.width, height: contentSize.height) }
    private var area: pv_view {
        pv_view(width: bounds.width, height: bounds.height, media_size: mediaSize.rawValue)
    }

    private func setZoom(_ zoom: pv_zoom) {
        self.zoom = zoom
        let rect = pv_view_zoomed(content, area, zoom)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        canvas.frame = CGRect(x: rect.x, y: rect.y, width: rect.width, height: rect.height)
        CATransaction.commit()
    }

    // MARK: Reading

    private func load() {
        if let left = reader {
            // A still that was just shown is ready to go back to. An
            // animation has moved on from its first frame.
            if let first = left.first, !left.source.isVideo, first.picture.bytes <= Self.largestPreload {
                preloads[left.source.file] = left
            } else {
                left.cancel()
            }
            reader = nil
        }
        frameTimer?.invalidate()
        pending = nil
        due = true
        guard let source else {
            show(nil)
            status = .empty
            updatePreloads()
            return
        }
        if canvas.contents != nil, staleTimer == nil {
            staleTimer = .scheduledTimer(withTimeInterval: Self.staleSeconds, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated { self?.show(nil) }
            }
        }
        status = .loading
        // Also when it was loading another one.
        updateLoading()
        if !source.isVideo, !source.thumbnailOnly, let preload = preloads.removeValue(forKey: source.file) ?? nil {
            reader = preload
            preload.preload = false
            if let first = preload.first { decoded(first, by: preload) }
        } else {
            let reader = Reader(source, preload: false, thumbnailer: thumbnailer)
            self.reader = reader
            start(reader)
        }
        updatePreloads()
    }

    /// Drops what is no longer a neighbour, and reads the new ones once the
    /// source is on screen.
    private func updatePreloads() {
        for (file, reader) in preloads where !neighbours.contains(file) {
            reader?.cancel()
            preloads[file] = nil
        }
        guard status == .ready else { return }
        for file in neighbours where file != source?.file && preloads[file] == nil {
            let reader = Reader(Source(file: file), preload: true, thumbnailer: thumbnailer)
            preloads[file] = .some(reader)
            start(reader)
        }
    }

    private func start(_ reader: Reader) {
        reader.start { [weak self, weak reader] result in
            guard let self, let reader, !reader.cancelled else { return }
            switch result {
            case .thumbnail(let picture): thumbnailRead(picture, by: reader)
            case .frame(let frame): decoded(frame, by: reader)
            case .failure: readFailed(reader)
            }
        }
    }

    private func thumbnailRead(_ picture: Picture, by reader: Reader) {
        guard reader === self.reader, status == .loading else { return }
        show(picture)
        if reader.source.thumbnailOnly { status = .ready }
    }

    private func decoded(_ frame: Frame, by reader: Reader) {
        guard reader === self.reader else {
            if frame.picture.bytes > Self.largestPreload {
                // Stays listed, so it isn't decoded over and over.
                preloads[reader.source.file] = .some(nil)
            } else {
                reader.first = frame
            }
            return
        }
        // Kept for coming back to a still; an animation moves on.
        reader.first = frame.duration == nil ? frame : nil
        pending = frame
        showPending()
    }

    private func readFailed(_ reader: Reader) {
        guard reader === self.reader else {
            // Read again when it is shown, which then says what is wrong.
            preloads[reader.source.file] = .some(nil)
            return
        }
        // An animation that breaks off stays at its last good frame.
        guard status != .ready else { return }
        show(nil)
        status = .failed
    }

    private func showPending() {
        guard due, let frame = pending, let reader else { return }
        pending = nil
        show(frame.picture)
        status = .ready
        // A still has nothing more to decode.
        if let duration = frame.duration {
            due = false
            let timer = Timer(timeInterval: duration, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.due = true
                    self?.showPending()
                }
            }
            frameTimer = timer
            // Also while a menu is open or the window is resized.
            RunLoop.main.add(timer, forMode: .common)
            reader.next()
        }
        updatePreloads()
    }

    private func show(_ picture: Picture?) {
        // The first picture of another file.
        let first = staleTimer != nil || canvas.contents == nil || picture == nil
        staleTimer?.invalidate()
        staleTimer = nil
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        canvas.contents = picture?.image
        contentSize = picture?.size ?? .zero
        setZoom(first ? pv_zoom(scale: 1, pan_x: 0, pan_y: 0) : pv_view_pan_by(content, area, zoom, 0, 0))
        CATransaction.commit()
    }
}

/// One picture of an image. Without a duration it is a still.
private struct Frame: Sendable {
    let picture: Picture
    let duration: TimeInterval?
}

/// Reads one file for a PictureView, once it has arrived.
@MainActor
private final class Reader {
    enum Result: Sendable {
        case thumbnail(Picture)
        case frame(Frame)
        case failure
    }

    let source: PictureView.Source
    /// The first frame, for when the view shows this file.
    var first: Frame?
    var cancelled: Bool { job.cancelled.value }
    /// It is for a neighbour, which isn't on screen yet.
    var preload: Bool

    private let job: Job
    /// What to read, each unless it isn't wanted, or once a job has it.
    private var thumbnail: Fetch?
    private var media: Fetch?
    private var tell: (@MainActor @Sendable (Result) -> Void)?

    init(_ source: PictureView.Source, preload: Bool, thumbnailer: Thumbnailer) {
        self.source = source
        self.preload = preload
        job = Job(source: source, thumbnailer: thumbnailer)
    }

    func cancel() {
        job.cancelled.value = true
        thumbnail = nil
        media = nil
    }

    /// `tell` hears of the first frame, and of the thumbnail before it if
    /// that is there.
    func start(_ tell: @escaping @MainActor @Sendable (Result) -> Void) {
        self.tell = tell
        let arrived: @MainActor @Sendable () -> Void = { [weak self] in self?.read() }
        if source.thumbnailOnly || !preload && !source.file.isFromWeb {
            thumbnail = Fetch(source.file, PV_PART_THUMBNAIL, done: arrived)
        }
        if !source.thumbnailOnly { media = Fetch(source.file, PV_PART_MEDIA, done: arrived) }
        read()
    }

    /// Decodes the next frame of an animation.
    func next() { run { $0.readFrame($1) } }

    /// Reads the files that have arrived and weren't read yet.
    private func read() {
        if let last = source.thumbnailOnly ? thumbnail : media, !last.pending, !last.ready {
            NSLog("Could not get %@: %s", source.file.name, pv_error_string(last.status))
            if last.status == PV_ERROR_SIGN_IN_REQUIRED, !preload { source.file.collection.signInNeeded?() }
            tell?(.failure)
            return
        }
        let thumbnail = thumbnail?.ready == true ? thumbnail : nil
        let media = media?.ready == true ? media : nil
        if thumbnail != nil { self.thumbnail = nil }
        if media != nil { self.media = nil }
        guard thumbnail != nil || media != nil else { return }
        run { job, tell in
            if let thumbnail { job.readThumbnail(thumbnail, tell) }
            if let media {
                job.media = media
                job.readFrame(tell)
            }
        }
    }

    private func run(_ work: @escaping @Sendable (Job, (Result) -> Void) -> Void) {
        guard let tell else { return }
        let job = job
        let queue = source.thumbnailOnly ? Decoders.thumbnails : Decoders.pictures
        queue.addOperation {
            guard !job.cancelled.value else { return }
            work(job) { result in
                DispatchQueue.main.async { MainActor.assumeIsolated { tell(result) } }
            }
        }
    }
}

/// The part of a Reader that runs on worker threads. One reads frames at a
/// time.
private final class Job: @unchecked Sendable {
    let cancelled = Flag()

    private let source: PictureView.Source
    private let thumbnailer: Thumbnailer
    /// Set before the first frame is read.
    var media: Fetch?
    private var animation: OpaquePointer?

    init(source: PictureView.Source, thumbnailer: Thumbnailer) {
        self.source = source
        self.thumbnailer = thumbnailer
    }

    deinit { pv_animation_release(animation) }

    func readThumbnail(_ fetch: Fetch, _ tell: (Reader.Result) -> Void) {
        if let picture = fetch.thumbnail(from: thumbnailer, onlyCached: !source.thumbnailOnly) {
            tell(.thumbnail(picture))
        } else if source.thumbnailOnly {
            tell(.failure)
        }
    }

    func readFrame(_ tell: (Reader.Result) -> Void) {
        guard let path = media?.path else { return }
        var image: UnsafeMutablePointer<pv_image>?
        var milliseconds: UInt32 = 0
        var status = Int32(PV_OK)
        if source.isVideo {
            status = pv_video_first_frame(path, &image)
        } else {
            if animation == nil { status = pv_animation_open(path, &animation) }
            if status == PV_OK { status = pv_animation_next_frame(animation, &image, &milliseconds) }
        }
        guard status == PV_OK, let image, let picture = Picture(taking: image) else {
            NSLog("Could not open %@: %s", source.file.name, pv_error_string(status))
            tell(.failure)
            return
        }
        tell(.frame(Frame(picture: picture, duration: milliseconds > 0 ? Double(milliseconds) / 1000 : nil)))
    }
}

/// A flag two threads share.
final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var set = false

    var value: Bool {
        get { lock.withLock { set } }
        set { lock.withLock { set = newValue } }
    }
}
