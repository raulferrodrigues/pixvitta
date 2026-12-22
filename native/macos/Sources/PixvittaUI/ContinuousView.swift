import AppKit
import CPixvitta

/// The open collection as one long column, laid out by the core. The file being
/// looked at is the one near the top of the view, and changes as it scrolls.
///
/// Files change height as their sizes become known, and all of them when the
/// column does. What is on screen then stays in place.
@MainActor
final class ContinuousView: NSScrollView {
    /// The user scrolled to another file.
    var onCurrentChange: ((Int) -> Void)?
    /// The current file moved in the view.
    var onMove: (() -> Void)?
    /// VoiceOver pressed the play mark of a video.
    var onPlay: ((Int) -> Void)?
    private(set) var current = 0
    /// Where the current video plays. Lives in the column, so it scrolls with
    /// it.
    var video: NSView? {
        didSet {
            if oldValue?.superview === column { oldValue?.removeFromSuperview() }
            if let video { column.addSubview(video, positioned: .above, relativeTo: nil) }
        }
    }
    /// How much of the view the controls cover, at the top and the bottom.
    var covered = NSEdgeInsets() {
        didSet {
            guard covered.top != oldValue.top || covered.bottom != oldValue.bottom else { return }
            keepingPlace {
                contentInsets = covered
                scrollerInsets = NSEdgeInsets()
            }
        }
    }
    /// How large the sign that a click plays a video is.
    var playMarkSize = 56.0 {
        didSet { if playMarkSize != oldValue { updatePlayMarks() } }
    }
    /// Whether the videos that aren't the current one say that a click plays
    /// them.
    var playable = true {
        didSet { if playable != oldValue { updateRows() } }
    }
    var mediaSize = MediaSize.nativeOrSmaller {
        didSet { if mediaSize != oldValue { keepingPlace {} } }
    }

    /// The gap the core leaves between files, kept above one that is gone to.
    private static let gap = 8.0
    /// The file crossing this part of the view's height is the current one.
    private static let currentLine = 0.4

    private let thumbnailer: Thumbnailer
    private let column = FlippedView()
    private var collection: Collection?
    private var places: OpaquePointer
    private var part = 1.0
    private var rows: [Int: PictureView] = [:]
    private var playMarks: [Int: NSView] = [:]
    /// For when the collection is loaded again.
    private var sizes: [MediaItem: CGSize] = [:]
    /// The current file was gone to, and stays at the top of the view.
    private var pinned = true
    /// The view is being moved by the layout, not by the user.
    private var adjusting = false
    private var settling = false
    /// The scroll that is under way changes the width.
    private var scrollWidens = false

    init(thumbnailer: Thumbnailer) {
        self.thumbnailer = thumbnailer
        places = pv_scroll_create(nil)
        super.init(frame: .zero)
        drawsBackground = false
        automaticallyAdjustsContentInsets = false
        hasVerticalScroller = true
        scrollerStyle = .overlay
        autohidesScrollers = true
        documentView = column
        contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: contentView)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    isolated deinit { pv_scroll_release(places) }

    /// Shows a collection from the given file, or nothing.
    func show(_ collection: Collection?, at index: Int) {
        guard collection !== self.collection else { return go(to: index) }
        for row in rows.values { remove(row) }
        rows = [:]
        for mark in playMarks.values { mark.removeFromSuperview() }
        playMarks = [:]
        self.collection = collection
        pv_scroll_release(places)
        places = pv_scroll_create(collection?.handle)
        var kept: [MediaItem: CGSize] = [:]
        if let collection, !sizes.isEmpty {
            for index in 0..<collection.count {
                guard let file = collection.item(at: index), let size = sizes[file] else { continue }
                kept[file] = size
                pv_scroll_set_item_size(places, index, pv_size(width: size.width, height: size.height))
            }
        }
        sizes = kept
        current = index
        pinned = true
        keepingPlace {}
    }

    /// Scrolls so that a file is at the top, and makes it the current one
    /// until the user scrolls.
    func go(to index: Int) {
        guard index != current, index >= 0, index < (collection?.count ?? 0) else { return }
        current = index
        pinned = true
        scroll(toY: rect(of: index).minY - Self.gap)
        updateRows()
        onMove?()
    }

    /// Makes a file on screen the current one without moving.
    func look(at index: Int) {
        guard index != current else { return }
        current = index
        pinned = false
        updateRows()
        onCurrentChange?(index)
        onMove?()
    }

    /// Brings the current file to the top when the view gets another size.
    func pin() { pinned = true }

    /// Makes the column wider by keyboard steps, or narrower.
    func widen(_ steps: Int32) { widen(to: pv_scroll_step_column(part, steps)) }

    private func widen(to part: Double) {
        guard part != self.part else { return }
        keepingPlace { self.part = part }
    }

    /// Pinching, or scrolling with Command or Control held, changes the width
    /// of the column, as either zooms an image by itself.
    override func magnify(with event: NSEvent) {
        widen(to: pv_scroll_zoom_column(part, 1 + event.magnification))
    }

    override func scrollWheel(with event: NSEvent) {
        // A trackpad's scroll stays what it was when it began, or letting go
        // of the key while it glides on would scroll the column away. A wheel
        // has no beginning.
        if !event.phase.isDisjoint(with: [.mayBegin, .began]) || event.phase.isEmpty && event.momentumPhase.isEmpty {
            scrollWidens = event.isZoom
        }
        guard scrollWidens else { return super.scrollWheel(with: event) }
        if event.momentumPhase.isEmpty { widen(to: pv_scroll_zoom_column(part, event.zoomFactor)) }
    }

    /// Taking the scroll events would otherwise turn off the system's
    /// smoothest scrolling.
    override class var isCompatibleWithResponsiveScrolling: Bool { true }

    /// Where the current file is in this view.
    var currentRect: CGRect { convert(rect(of: current), from: column) }

    func file(at point: CGPoint) -> Int? {
        let point = column.convert(point, from: self)
        return rows.first { $0.value.frame.contains(point) }?.key
    }

    /// Scrolls for a key. Whether it was one that scrolls.
    func press(_ key: Key, shift: Bool, isRepeat: Bool, onVideo: Bool) -> Bool {
        let page = visibleHeight * 0.85
        switch key {
        case .down: scroll(by: 80, smoothly: !isRepeat)
        case .up: scroll(by: -80, smoothly: !isRepeat)
        case .pageDown: scroll(by: page, smoothly: !isRepeat)
        case .pageUp: scroll(by: -page, smoothly: !isRepeat)
        case .home: scroll(by: -.greatestFiniteMagnitude, smoothly: false)
        case .end: scroll(by: .greatestFiniteMagnitude, smoothly: false)
        // Space keeps playing and pausing while a video is current.
        case .space where !onVideo: scroll(by: shift ? -page : page, smoothly: !isRepeat)
        default: return false
        }
        return true
    }

    // MARK: Layout

    private func rect(of index: Int) -> CGRect {
        let rect = pv_scroll_item(places, index)
        return CGRect(x: rect.x, y: rect.y, width: rect.width, height: rect.height)
    }

    private var visibleHeight: Double { max(0, bounds.height - covered.top - covered.bottom) }
    /// The part of the column at the top of the view, below what covers it.
    private var y: Double { contentView.bounds.minY + covered.top }
    private var maxY: Double { max(0, pv_scroll_height(places) - visibleHeight) }

    override func setFrameSize(_ newSize: NSSize) {
        guard newSize != frame.size else { return }
        keepingPlace { super.setFrameSize(newSize) }
    }

    /// Makes a change to the layout, and scrolls so that the current file
    /// stays on screen.
    private func keepingPlace(_ change: () -> Void) {
        let held = pv_scroll_hold(places, y, visibleHeight, current)
        adjusting = true
        change()
        pv_scroll_set_view(places, bounds.width, part, mediaSize.rawValue)
        column.setFrameSize(CGSize(width: bounds.width, height: max(pv_scroll_height(places), visibleHeight)))
        adjusting = false
        scroll(toY: pinned ? rect(of: current).minY - Self.gap : pv_scroll_held(places, held))
        updateRows()
        onMove?()
    }

    private func scroll(toY y: Double) {
        adjusting = true
        contentView.setBoundsOrigin(CGPoint(x: 0, y: min(max(y, 0), maxY) - covered.top))
        reflectScrolledClipView(contentView)
        adjusting = false
    }

    private func scroll(by distance: Double, smoothly: Bool) {
        let origin = CGPoint(x: 0, y: min(max(y + distance, 0), maxY) - covered.top)
        guard smoothly, !Motion.isReduced else {
            contentView.setBoundsOrigin(origin)
            reflectScrolledClipView(contentView)
            return
        }
        NSAnimationContext.runAnimationGroup { animation in
            animation.duration = 0.18
            animation.timingFunction = CAMediaTimingFunction(name: .easeOut)
            contentView.animator().setBoundsOrigin(origin)
        }
        reflectScrolledClipView(contentView)
    }

    @objc private func scrolled() {
        guard !adjusting, let collection, collection.count > 0 else { return }
        pinned = false
        updateRows()
        let next = y <= 0 ? 0 : y >= maxY ? collection.count - 1
            : pv_scroll_item_at(places, y + visibleHeight * Self.currentLine)
        // Pushing against either end doesn't choose another file.
        if next != current, maxY > 0 {
            current = next
            onCurrentChange?(next)
        }
        onMove?()
    }

    /// Keeps views for the files on screen, and those within a screen of it
    /// either way.
    private func updateRows() {
        var wanted = 0..<0
        if let collection, collection.count > 0, bounds.width > 0, visibleHeight > 0 {
            wanted = pv_scroll_item_at(places, y - bounds.height)..<pv_scroll_item_at(places, y + 2 * bounds.height) + 1
        }
        for (index, row) in rows where !wanted.contains(index) {
            remove(row)
            rows[index] = nil
        }
        for index in wanted {
            let row = rows[index] ?? addRow(index)
            row.frame = rect(of: index)
        }
        video?.frame = rect(of: current)
        updatePlayMarks()
    }

    private func updatePlayMarks() {
        let videos = rows.filter { index, row in
            playable && index != current && row.source?.isVideo == true && row.status == .ready
        }
        for (index, mark) in playMarks where videos[index] == nil {
            mark.removeFromSuperview()
            playMarks[index] = nil
        }
        for index in videos.keys {
            let mark = playMarks[index] ?? addPlayMark(index)
            let (place, side) = (rect(of: index), playMarkSize)
            mark.frame = CGRect(x: place.midX - side / 2, y: place.midY - side / 2, width: side, height: side)
        }
    }

    private func addPlayMark(_ index: Int) -> NSView {
        let mark = Overlay(PlayMark { [weak self] in self?.onPlay?(index) }, takesMouse: false)
        mark.setShown(true)
        column.addSubview(mark, positioned: .above, relativeTo: nil)
        playMarks[index] = mark
        return mark
    }

    private func addRow(_ index: Int) -> PictureView {
        let row = PictureView(thumbnailer: thumbnailer)
        row.mediaSize = .fitWindow
        row.layer?.backgroundColor = NSColor.white.withAlphaComponent(0.04).cgColor
        row.onChange = { [weak self] row in self?.rowChanged(row, index) }
        column.addSubview(row, positioned: .below, relativeTo: nil)
        rows[index] = row
        if let collection, let file = collection.item(at: index) {
            row.source = PictureView.Source(file: file, isVideo: collection.isVideo(at: index))
        }
        return row
    }

    private func remove(_ row: PictureView) {
        row.leave()
        row.removeFromSuperview()
    }

    private func rowChanged(_ row: PictureView, _ index: Int) {
        if row.status == .ready { row.layer?.backgroundColor = nil }
        updatePlayMarks()
        guard let file = row.source?.file else { return }
        if row.status == .failed, !row.subviews.contains(where: { $0 is FailureLabel }) {
            row.addSubview(FailureLabel(file: file, in: row.bounds))
        }
        let size = row.contentSize
        guard size.width > 0, size.height > 0, sizes[file] != size else { return }
        sizes[file] = size
        // Sizes tend to arrive together, so the layout settles once for all.
        guard !settling else { return }
        settling = true
        DispatchQueue.main.async { [weak self] in self?.settle() }
    }

    private func settle() {
        settling = false
        keepingPlace {
            for (index, row) in rows {
                guard let file = row.source?.file, let size = sizes[file] else { continue }
                pv_scroll_set_item_size(places, index, pv_size(width: size.width, height: size.height))
            }
        }
    }
}

/// Says in a row of the column that its file can't be shown.
private final class FailureLabel: NSTextField {
    init(file: MediaItem, in bounds: CGRect) {
        super.init(frame: CGRect(x: 16, y: bounds.midY - 10, width: max(0, bounds.width - 32), height: 20))
        stringValue = "Could not load \(file.name)."
        isEditable = false
        isBordered = false
        drawsBackground = false
        alignment = .center
        lineBreakMode = .byTruncatingMiddle
        textColor = .secondaryLabelColor
        autoresizingMask = [.width, .minYMargin, .maxYMargin]
    }

    required init?(coder: NSCoder) { fatalError("not used") }
}

final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}
