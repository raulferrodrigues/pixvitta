import AppKit
import CPixvitta
import SwiftUI

/// The keys the stage knows that aren't in the menus.
enum Key {
    case left, right, up, down, pageUp, pageDown, home, end, space, escape, keypad0
    case character(String)

    init?(_ event: NSEvent) {
        switch event.specialKey {
        case .leftArrow: self = .left
        case .rightArrow: self = .right
        case .upArrow: self = .up
        case .downArrow: self = .down
        case .pageUp: self = .pageUp
        case .pageDown: self = .pageDown
        case .home: self = .home
        case .end: self = .end
        default:
            guard let text = event.charactersIgnoringModifiers else { return nil }
            self = text == "0" && event.modifierFlags.contains(.numericPad) ? .keypad0 : text == " " ? .space : text == "\u{1b}" ? .escape : .character(text.lowercased())
        }
    }
}

/// The open collection's media, one file at a time or as a column, with the
/// controls that float over it. It also takes the keys, the gestures and the
/// drops.
@MainActor
final class Stage: NSView {
    /// Hears whether the window's own controls should show.
    var onToolbarShown: ((Bool) -> Void)?
    /// Makes the menu for a file.
    var fileMenu: ((MediaItem, _ isVideo: Bool) -> NSMenu)?

    private let viewer: Viewer
    private let player: Player
    private let controls = VideoControlsState()

    private let picture: PictureView
    private let column: ContinuousView
    private let shade: Overlay
    private let videoBar: Overlay
    private let previousButton: Overlay
    private let nextButton: Overlay
    private let tray: Overlay
    private let download: Overlay
    private let flash: Overlay
    private let notice: Overlay
    private let message: Overlay
    private let start: Overlay
    private let spinner = NSProgressIndicator()
    private let flashed = FlashState()

    /// Where the pointer is in the window's content, if it is in it.
    private var pointer: CGPoint?
    private var idleTimer: Timer?
    private var flashTimer: Timer?
    private var spinnerTimer: Timer?
    private var busy = false
    private var shownFile: MediaItem?
    private var shownCollection: Collection?
    /// The video to play as soon as it is the current one.
    private var playing: MediaItem?
    /// The mouse went down here, and hasn't moved or been let go since.
    private var pressed: CGPoint?
    private var panning = false

    /// How many times its normal size what floats over the media is.
    private var scale: Double { viewer.interfaceScale }
    private var trayHeight: Double { 84 * scale }
    private var margin: Double { 12 * scale }

    init(viewer: Viewer, player: Player, updates: Updates) {
        self.viewer = viewer
        self.player = player
        picture = PictureView(thumbnailer: viewer.thumbnailer)
        column = ContinuousView(thumbnailer: viewer.thumbnailer)
        shade = Overlay(LinearGradient(colors: [.black.opacity(0.6), .clear], startPoint: .top, endPoint: .bottom),
                        takesMouse: false)
        videoBar = Overlay(VideoControls(viewer: viewer, player: player, state: controls).followingInterfaceZoom(of: viewer))
        previousButton = Overlay(StepButton(viewer: viewer, by: -1).followingInterfaceZoom(of: viewer))
        nextButton = Overlay(StepButton(viewer: viewer, by: 1).followingInterfaceZoom(of: viewer))
        tray = Overlay(glass: Filmstrip(viewer: viewer, axis: .horizontal), cornerRadius: 24)
        download = Overlay(CurrentDownload(viewer: viewer).followingInterfaceZoom(of: viewer), takesMouse: false)
        flash = Overlay(FilenameFlash(state: flashed).followingInterfaceZoom(of: viewer), takesMouse: false)
        notice = Overlay(ErrorNotice(viewer: viewer).followingInterfaceZoom(of: viewer))
        message = Overlay(StageMessage(viewer: viewer).followingInterfaceZoom(of: viewer))
        start = Overlay(StartScreen(viewer: viewer, updates: updates)
            .followingInterfaceZoom(of: viewer, needing: CGSize(width: 640, height: 420)))
        super.init(frame: .zero)
        wantsLayer = true
        spinner.style = .spinning
        spinner.controlSize = .regular
        spinner.isDisplayedWhenStopped = false
        for view in [picture, column, player.view, shade, message, previousButton, nextButton, tray, videoBar, download, flash, spinner,
                     start, notice] {
            addSubview(view)
        }
        column.onCurrentChange = { [weak viewer] index in viewer?.show(index) }
        column.onPlay = { [weak self] index in self?.play(index) }
        column.onMove = { [weak self] in self?.placeVideoBar() }
        picture.onChange = { [weak self] _ in self?.updateOverlays() }
        registerForDraggedTypes([.fileURL])
        autoupdate(self) { $0.update() }
        autoupdate(self) { $0.updatePlayer() }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    private var continuous: Bool { viewer.settings.continuous && viewer.count > 0 }
    private var immersive: Bool { viewer.settings.arrangement == .immersive }
    private var trayShown: Bool { immersive && viewer.filmstripVisible && viewer.count > 0 }

    /// The window goes into full screen, or leaves it. The video that is
    /// watched shouldn't end up off the screen.
    func fullScreenWillChange() {
        if viewer.currentIsVideo { column.pin() }
    }

    /// The window went into full screen, or left it.
    func fullScreenChanged(to fullScreen: Bool) { controls.fullScreen = fullScreen }

    // MARK: Following the viewer

    private func update() {
        let settings = viewer.settings
        let (file, isVideo) = (viewer.current, viewer.currentIsVideo)
        // The source first: the file to show may be a decoded neighbour.
        picture.source = continuous ? nil
            : file.map { PictureView.Source(file: $0, isVideo: isVideo, thumbnailOnly: isVideo) }
        picture.neighbours = continuous ? [] : viewer.neighbours
        picture.mediaSize = settings.size
        column.isHidden = !continuous
        column.mediaSize = settings.size
        column.playable = settings.video_controls
        column.playMarkSize = 56 * scale
        column.show(continuous ? viewer.collection : nil, at: viewer.index)
        placeVideo()

        player.setVolume(settings.video_volume)
        player.setMuted(settings.video_muted)
        player.setLooping(viewer.looping)
        let reloaded = viewer.collection !== shownCollection
        shownCollection = viewer.collection
        if reloaded { picture.retry() }
        if file != shownFile || reloaded && player.failed {
            shownFile = file
            // A drag belongs to the video it started on.
            controls.endScrub()
            player.load(isVideo ? file : nil, paused: !settings.video_autoplay && file != playing)
            playing = nil
            wake()
            flashName()
        }
        updatePicture()
        _ = (viewer.loading, viewer.downloads.entries, viewer.error, viewer.notice, viewer.sourcesVisible)
        needsLayout = true
        updateOverlays()
    }

    private func updatePlayer() {
        _ = (player.size, player.failed, player.paused, controls.scrubbing, controls.focused)
        updatePicture()
        needsLayout = true
        updateOverlays()
    }

    /// A video that failed keeps no still behind the message that says so.
    private func updatePicture() {
        picture.waiting = !continuous && viewer.currentIsVideo && player.loading
        picture.isHidden = continuous || viewer.currentIsVideo && player.failed
    }

    private func placeVideo() {
        if continuous {
            if column.video == nil {
                player.view.removeFromSuperview()
                column.video = player.view
            }
        } else if player.view.superview !== self {
            column.video = nil
            addSubview(player.view, positioned: .below, relativeTo: shade)
        }
    }

    /// Shows the name of a file that has just come on screen, when the title
    /// bar isn't there to say it.
    private func flashName() {
        flashTimer?.invalidate()
        guard let file = viewer.current, !toolbarShown else {
            flash.setShown(false)
            return
        }
        flashed.name = file.longName
        flash.setShown(true)
        flashTimer = .scheduledTimer(withTimeInterval: 1.4, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.flash.setShown(false) }
        }
    }

    /// Not at once, so that what loads quickly doesn't make it blink.
    private func setBusy(_ busy: Bool) {
        guard busy != self.busy else { return }
        self.busy = busy
        spinnerTimer?.invalidate()
        guard busy else { return spinner.stopAnimation(nil) }
        spinnerTimer = .scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.spinner.startAnimation(nil) }
        }
    }

    // MARK: What shows

    /// How far the toolbar reaches into the content.
    private var toolbarHeight: Double {
        guard let window, let content = window.contentView else { return 0 }
        return max(0, content.bounds.height - window.contentLayoutRect.maxY)
    }

    private var toolbarShown: Bool {
        guard viewer.count > 0, viewer.settings.auto_hide_controls else { return true }
        return near(CGRect(x: 0, y: 0, width: .greatestFiniteMagnitude, height: toolbarHeight), within: 36)
    }

    /// Whether the pointer is within `margin` of a part of the window.
    private func near(_ area: CGRect, within margin: Double) -> Bool {
        guard let pointer else { return false }
        return area.insetBy(dx: -margin, dy: -margin).contains(pointer)
    }

    private func updateOverlays() {
        let hides = viewer.settings.auto_hide_controls
        let (hasFiles, opened) = (viewer.count > 0, viewer.collection != nil)
        start.setShown(!opened && !viewer.loading)
        message.setShown(opened && (!hasFiles || failed))
        let sides = immersive && hasFiles
        previousButton.setShown(sides && (!hides || near(convertToWindow(previousButton.frame), within: 90)))
        nextButton.setShown(sides && (!hides || near(convertToWindow(nextButton.frame), within: 90)))
        tray.setShown(trayShown && (!hides || near(convertToWindow(tray.frame), within: 40)))
        videoBar.setShown(videoBarShown)
        // The keys shouldn't stay with a slider that is gone.
        if !videoBarShown, let focused = window?.firstResponder as? NSView, focused.isDescendant(of: videoBar) {
            window?.makeFirstResponder(self)
        }
        player.positionShown = videoBarShown
        download.setShown(viewer.downloads.state(of: viewer.current)?.started == true)
        // The panel says it itself.
        notice.setShown((viewer.error ?? viewer.notice) != nil && !(viewer.sourcesVisible && opened))
        shade.setShown(hasFiles && mediaArea.minY == 0 && toolbarShown)
        onToolbarShown?(toolbarShown)

        // One from the web shows as loading by itself.
        let decoding = hasFiles && viewer.current?.isFromWeb == false && !continuous && !viewer.currentIsVideo
            && picture.status == .loading
        setBusy(viewer.loading && !opened || decoding)
    }

    private var failed: Bool {
        guard viewer.count > 0, !continuous else { return false }
        return viewer.currentIsVideo ? player.failed : picture.status == .failed
    }

    private var videoBarShown: Bool {
        guard viewer.count > 0, viewer.currentIsVideo, !player.failed, viewer.settings.video_controls else { return false }
        return controls.awake || controls.scrubbing || controls.focused || player.paused || near(convertToWindow(videoBar.frame), within: 0)
    }

    private func convertToWindow(_ rect: CGRect) -> CGRect {
        guard let content = window?.contentView else { return rect }
        let rect = convert(rect, to: content)
        return content.isFlipped ? rect
            : CGRect(x: rect.minX, y: content.bounds.height - rect.maxY, width: rect.width, height: rect.height)
    }

    /// The pointer moved: the video's controls stay for a moment.
    private func wake() {
        controls.awake = true
        idleTimer?.invalidate()
        idleTimer = .scheduledTimer(withTimeInterval: 1.6, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.rest() }
        }
    }

    private func rest() {
        controls.awake = false
        updateOverlays()
        if viewer.currentIsVideo, !player.paused, !videoBar.shown, pointer != nil, window?.isKeyWindow == true {
            NSCursor.setHiddenUntilMouseMoves(true)
        }
    }

    // MARK: Layout

    /// Where the media goes: beside the controls when they stay, or under
    /// them when they float or fade.
    private var mediaArea: CGRect {
        let top = immersive || viewer.settings.auto_hide_controls ? 0 : toolbarHeight
        return CGRect(x: 0, y: top, width: bounds.width, height: max(0, bounds.height - top))
    }

    override func layout() {
        super.layout()
        let area = mediaArea
        picture.frame = area
        column.frame = bounds
        column.covered = NSEdgeInsets(top: viewer.settings.auto_hide_controls ? 0 : toolbarHeight, left: 0,
                                      bottom: trayShown && !viewer.settings.auto_hide_controls ? trayInset : 0, right: 0)
        if !continuous { player.view.frame = videoFrame(in: area) }

        tray.frame = CGRect(x: margin, y: bounds.height - trayHeight - margin,
                            width: max(0, bounds.width - 2 * margin), height: trayHeight)
        let button = 52 * scale
        let middle = toolbarHeight + (bounds.height - toolbarHeight - trayInset - button) / 2
        previousButton.frame = CGRect(x: margin, y: middle, width: button, height: button)
        nextButton.frame = CGRect(x: bounds.width - margin - button, y: middle, width: button, height: button)

        shade.frame = CGRect(x: 0, y: 0, width: bounds.width, height: toolbarHeight * 1.8)
        start.frame = bounds
        message.frame = area
        spinner.sizeToFit()
        spinner.setFrameOrigin(CGPoint(x: area.midX - spinner.frame.width / 2, y: area.midY - spinner.frame.height / 2))
        let line = 44 * scale
        let above = trayInset + (viewer.currentIsVideo && viewer.settings.video_controls ? 64 * scale : 0)
        flash.frame = CGRect(x: 40, y: bounds.height - above - line - margin, width: max(0, bounds.width - 80),
                             height: line)
        notice.frame = CGRect(x: 40, y: bounds.height - above - 64 * scale - margin, width: max(0, bounds.width - 80),
                              height: 64 * scale)
        let (mark, edge) = (36 * scale, 18 * scale)
        download.frame = CGRect(x: bounds.width - mark - edge, y: bounds.height - above - mark - edge, width: mark, height: mark)
        placeVideoBar()
        updateOverlays()
    }

    private var trayInset: Double { trayShown ? trayHeight + margin : 0 }

    private func videoFrame(in area: CGRect) -> CGRect {
        let size = player.size == .zero ? picture.contentSize : player.size
        let rect = pv_view_fit(pv_size(width: size.width, height: size.height),
                               pv_view(width: area.width, height: area.height, media_size: viewer.settings.media_size))
        return backingAlignedRect(CGRect(x: area.minX + rect.x, y: area.minY + rect.y, width: rect.width,
                                         height: rect.height), options: .alignAllEdgesNearest)
    }

    /// At the bottom of the stage, or of the current video in the column.
    private func placeVideoBar() {
        var area = CGRect(x: 0, y: 0, width: bounds.width, height: bounds.height - trayInset)
        if continuous { area = area.intersection(convert(column.currentRect, from: column)) }
        let height = 52 * scale
        let width = min(680 * scale, max(0, area.width - 2 * margin))
        let wide = width > 380 * scale
        if controls.wide != wide { controls.wide = wide }
        videoBar.frame = area.isNull ? .zero
            : CGRect(x: area.midX - width / 2, y: area.maxY - height - margin, width: width, height: height)
    }

    // MARK: Pointer

    /// Follows the pointer over the whole window, the sidebar and the title
    /// bar too.
    func follow(_ content: NSView) {
        content.addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self))
    }

    override func mouseMoved(with event: NSEvent) { pointerMoved(event) }
    override func mouseEntered(with event: NSEvent) { pointerMoved(event) }

    override func mouseExited(with event: NSEvent) {
        pointer = nil
        controls.awake = false
        updateOverlays()
    }

    private func pointerMoved(_ event: NSEvent) {
        guard let content = window?.contentView else { return }
        pointer = CGPoint(x: event.locationInWindow.x, y: content.bounds.height - event.locationInWindow.y)
        wake()
        updateOverlays()
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        pressed = event.locationInWindow
        panning = !continuous && picture.zoomed
        if panning { NSCursor.closedHand.push() }
    }

    override func mouseDragged(with event: NSEvent) {
        if panning {
            pressed = nil
            picture.pan(by: CGSize(width: event.deltaX, height: event.deltaY))
        } else if let start = pressed,
                  hypot(event.locationInWindow.x - start.x, event.locationInWindow.y - start.y) > 3 {
            // What can't be panned moves the window, as its title bar would.
            pressed = nil
            window?.performDrag(with: event)
        }
    }

    override func mouseUp(with event: NSEvent) {
        if panning { NSCursor.pop() }
        panning = false
        guard pressed != nil else { return }
        pressed = nil
        guard viewer.settings.video_controls else { return }
        if continuous {
            guard let index = column.file(at: column.convert(event.locationInWindow, from: nil)),
                  viewer.collection?.isVideo(at: index) == true else { return }
            if index != viewer.index { return play(index) }
        }
        if viewer.currentIsVideo { togglePlayback() }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        guard let collection = viewer.collection, viewer.count > 0 else { return nil }
        let point = column.convert(event.locationInWindow, from: nil)
        guard let index = continuous ? column.file(at: point) : viewer.index, let file = collection.item(at: index)
        else { return nil }
        return fileMenu?(file, collection.isVideo(at: index))
    }

    override func scrollWheel(with event: NSEvent) {
        guard !continuous else { return }
        let zooms = event.isZoom
        if !zooms, viewer.currentIsVideo || !picture.zoomed { return stepBySwiping(event) }
        guard !viewer.currentIsVideo else { return }
        let point = picture.convert(event.locationInWindow, from: nil)
        let precise = event.hasPreciseScrollingDeltas
        if zooms {
            picture.zoom(by: event.zoomFactor, at: point)
        } else {
            // A wheel notch pans 120 points, as in the other apps.
            let unit = precise ? 1.0 : 120
            picture.pan(by: CGSize(width: event.scrollingDeltaX * unit, height: event.scrollingDeltaY * unit))
        }
    }

    /// Two fingers moved sideways go to the next file or the previous one, as
    /// between the pages of a browser, if the system's setting for that is on.
    /// It says when a swipe went far enough, and which way fingers move pages.
    private func stepBySwiping(_ event: NSEvent) {
        guard event.phase == .began || event.phase == .changed, NSEvent.isSwipeTrackingFromScrollEventsEnabled,
              abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY) else { return }
        let (left, right) = (viewer.canStep(-1), viewer.canStep(1))
        event.trackSwipeEvent(dampenAmountThresholdMin: right ? -1 : 0, max: left ? 1 : 0) {
            [weak viewer] amount, phase, _, _ in
            // Reported once, as the fingers are lifted.
            guard phase == .ended, amount != 0 else { return }
            MainActor.assumeIsolated { viewer?.step(amount < 0 ? 1 : -1) }
        }
    }

    /// Three fingers moved sideways, if the system's setting for swiping
    /// between pages is on for them.
    override func swipe(with event: NSEvent) {
        guard event.deltaX != 0 else { return super.swipe(with: event) }
        viewer.step(event.deltaX > 0 ? -1 : 1)
    }

    override func magnify(with event: NSEvent) {
        // The column takes its own; this one was over a control on top of it.
        if continuous { return column.magnify(with: event) }
        guard !viewer.currentIsVideo else { return }
        picture.zoom(by: 1 + event.magnification, at: picture.convert(event.locationInWindow, from: nil))
    }

    /// Two fingers tapped twice: closer to that point, or all of it again.
    override func smartMagnify(with event: NSEvent) {
        guard !continuous, !viewer.currentIsVideo else { return }
        if picture.zoomed {
            picture.resetZoom()
        } else {
            picture.zoom(by: 2.5, at: picture.convert(event.locationInWindow, from: nil))
        }
    }

    // MARK: Keys and menus

    override func keyDown(with event: NSEvent) {
        let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard let key = Key(event), press(key, modifiers, isRepeat: event.isARepeat) else {
            return super.keyDown(with: event)
        }
    }

    /// The arrows, F, Escape and Space on a video work with any modifier held,
    /// as in the Electron app.
    private func press(_ key: Key, _ modifiers: NSEvent.ModifierFlags, isRepeat: Bool) -> Bool {
        let typed = modifiers.isSubset(of: .shift)
        switch key {
        case .character("?") where typed:
            // Held, it would open and close the window over and over.
            if !isRepeat { NSApp.sendAction(#selector(Commands.showShortcuts), to: nil, from: self) }
            return true
        case .character("f"):
            if !isRepeat { window?.toggleFullScreen(nil) }
            return true
        case .escape where window?.styleMask.contains(.fullScreen) == true:
            window?.toggleFullScreen(nil)
            return true
        default: break
        }
        guard viewer.count > 0 else { return false }
        if continuous, typed,
           column.press(key, shift: modifiers == .shift, isRepeat: isRepeat, onVideo: viewer.currentIsVideo) {
            return true
        }
        switch key {
        case .right: viewer.step(1)
        case .left: viewer.step(-1)
        case .space where viewer.currentIsVideo, .character("k") where viewer.currentIsVideo && typed:
            if !isRepeat { togglePlayback() }
        case .character("j") where viewer.currentIsVideo && typed: seek(by: -5)
        case .character("l") where viewer.currentIsVideo && typed: seek(by: 5)
        // Not in a mix that has a folder too, as the toolbar's button.
        case .keypad0 where modifiers.isEmpty && viewer.collection?.canSort == false:
            if !isRepeat { NSApp.sendAction(#selector(Commands.download), to: nil, from: nil) }
        default: return false
        }
        return true
    }

    /// Plays a video that is on screen in the column, where it is.
    private func play(_ index: Int) {
        playing = viewer.collection?.item(at: index)
        column.look(at: index)
    }

    func togglePlayback() {
        player.setPaused(!player.paused)
        wake()
        updateOverlays()
    }

    func seek(by seconds: Double) {
        player.seek(by: seconds)
        wake()
        updateOverlays()
    }

    /// Zooms the image, or changes the width of the column.
    func zoom(_ steps: Int32) {
        if continuous { column.widen(steps) } else if !viewer.currentIsVideo { picture.stepZoom(steps) }
    }

    func resetZoom() {
        if continuous { column.widen(100) } else { picture.resetZoom() }
    }

    // MARK: Drops

    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        droppedFiles(sender).isEmpty ? [] : .generic
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        let urls = droppedFiles(sender)
        guard !urls.isEmpty else { return false }
        viewer.openChosen(urls)
        return true
    }

    private func droppedFiles(_ sender: any NSDraggingInfo) -> [URL] {
        sender.draggingPasteboard.readObjects(forClasses: [NSURL.self],
                                              options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
    }
}

/// Something that floats over the media and can fade away. While it is away
/// it doesn't take the mouse.
@MainActor
final class Overlay: NSView {
    /// Not until it is told to.
    private(set) var shown = false
    private let takesMouse: Bool
    private let content: NSView

    init(_ view: some View, takesMouse: Bool = true) {
        let host = NSHostingView(rootView: view)
        // The stage decides the size.
        host.sizingOptions = []
        host.safeAreaRegions = []
        content = host
        self.takesMouse = takesMouse
        super.init(frame: .zero)
        fill()
    }

    init(glass view: NSView, cornerRadius: Double) {
        let glass = NSGlassEffectView()
        glass.cornerRadius = cornerRadius
        glass.contentView = view
        content = glass
        takesMouse = true
        super.init(frame: .zero)
        fill()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    private func fill() {
        content.autoresizingMask = [.width, .height]
        addSubview(content)
        alphaValue = 0
        isHidden = true
    }

    override func hitTest(_ point: NSPoint) -> NSView? { shown && takesMouse ? super.hitTest(point) : nil }

    func setShown(_ shown: Bool) {
        guard shown != self.shown else { return }
        self.shown = shown
        if shown { isHidden = false }
        fade(to: shown ? 1 : 0) { [weak self] in
            // Out of the way of the keyboard and VoiceOver too.
            if let self, !self.shown { isHidden = true }
        }
    }
}

extension NSEvent {
    /// Whether a scroll zooms.
    var isZoom: Bool { !modifierFlags.isDisjoint(with: [.command, .control]) }
    /// How much such a scroll zooms.
    var zoomFactor: Double {
        hasPreciseScrollingDeltas ? pv_view_touchpad_zoom_factor(scrollingDeltaY)
            : pv_view_wheel_zoom_factor(scrollingDeltaY)
    }
}

extension NSView {
    /// The view has the new opacity at once, and is seen to fade to it.
    func fade(to alpha: Double, then: @escaping @MainActor () -> Void = {}) {
        NSAnimationContext.runAnimationGroup { animation in
            animation.duration = Motion.duration(0.2)
            animation.allowsImplicitAnimation = true
            alphaValue = alpha
        } completionHandler: {
            MainActor.assumeIsolated(then)
        }
    }
}
