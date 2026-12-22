import AppKit
import CPixvitta
import SwiftUI

/// The thumbnails of the open collection in a row or a column. Clicking one shows
/// that file, and the one being shown scrolls into view.
@MainActor
final class Filmstrip: NSView, NSCollectionViewDataSource {
    private let viewer: Viewer
    private let axis: NSUserInterfaceLayoutOrientation
    private let scroll = NSScrollView()
    private let grid = StripCollectionView()
    private let flow = NSCollectionViewFlowLayout()
    private var collection: Collection?
    private var selected = -1

    init(viewer: Viewer, axis: NSUserInterfaceLayoutOrientation) {
        self.viewer = viewer
        self.axis = axis
        super.init(frame: .zero)
        flow.scrollDirection = axis == .vertical ? .vertical : .horizontal
        flow.minimumLineSpacing = 8
        flow.minimumInteritemSpacing = 8
        flow.sectionInset = axis == .vertical
            ? NSEdgeInsets(top: 8, left: 12, bottom: 12, right: 12) : NSEdgeInsets(top: 8, left: 8, bottom: 8, right: 8)
        grid.collectionViewLayout = flow
        grid.backgroundColors = [.clear]
        grid.dataSource = self
        grid.register(StripItem.self, forItemWithIdentifier: StripItem.identifier)
        grid.onClick = { [weak viewer] index in viewer?.show(index) }
        scroll.documentView = grid
        scroll.drawsBackground = false
        scroll.scrollerStyle = .overlay
        scroll.hasVerticalScroller = axis == .vertical
        scroll.hasHorizontalScroller = axis == .horizontal
        scroll.autohidesScrollers = true
        // The sidebar's safe area keeps the thumbnails clear of the toolbar.
        scroll.automaticallyAdjustsContentInsets = axis == .vertical
        addSubview(scroll)
        setAccessibilityLabel("Filmstrip")
        autoupdate(self) { $0.update() }
        autoupdate(self) { $0.showDownloads() }
        autoupdate(self) { $0.showGlow() }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        // A strip that isn't shown yet may have no room for any.
        if scroll.frame != bounds, itemSize.width >= 1 {
            // First, as the old thumbnails don't fit in a smaller strip.
            flow.itemSize = itemSize
            scroll.frame = bounds
            reveal(selected, animated: false)
        }
    }

    private func update() {
        let (collection, index) = (viewer.collection, viewer.index)
        if collection !== self.collection {
            self.collection = collection
            selected = index
            grid.reloadData()
            grid.layoutSubtreeIfNeeded()
            reveal(index, animated: false)
        } else if index != selected {
            let left = grid.item(at: selected) as? StripItem
            selected = index
            left?.isCurrent = false
            (grid.item(at: index) as? StripItem)?.isCurrent = true
            reveal(index, animated: true)
        }
    }

    private func showDownloads() {
        let (downloads, scale) = (viewer.downloads, viewer.interfaceScale)
        for item in grid.visibleItems() { (item as? StripItem)?.showDownload(downloads, scale: scale) }
    }

    private func showGlow() {
        let glows = viewer.settings.glow_effects
        for item in grid.visibleItems() { (item as? StripItem)?.glows = glows }
    }

    /// Brings a thumbnail to the middle, unless it is all in view with the
    /// ones next to it.
    private func reveal(_ index: Int, animated: Bool) {
        guard let collection, index >= 0, index < collection.count,
              let frame = flow.layoutAttributesForItem(at: IndexPath(item: index, section: 0))?.frame
        else { return }
        let position: NSCollectionView.ScrollPosition = axis == .vertical ? .centeredVertically : .centeredHorizontally
        let near = axis == .vertical ? frame.insetBy(dx: 0, dy: -frame.height * 0.6)
            : frame.insetBy(dx: -frame.width * 0.6, dy: 0)
        guard !grid.visibleRect.contains(near.intersection(grid.bounds)) else { return }
        let paths: Set = [IndexPath(item: index, section: 0)]
        guard animated, !Motion.isReduced else { return grid.scrollToItems(at: paths, scrollPosition: position) }
        NSAnimationContext.runAnimationGroup { animation in
            animation.duration = 0.2
            grid.animator().scrollToItems(at: paths, scrollPosition: position)
        }
    }

    func collectionView(_ collectionView: NSCollectionView, numberOfItemsInSection section: Int) -> Int {
        collection?.count ?? 0
    }

    func collectionView(_ collectionView: NSCollectionView,
                        itemForRepresentedObjectAt indexPath: IndexPath) -> NSCollectionViewItem {
        let item = collectionView.makeItem(withIdentifier: StripItem.identifier, for: indexPath)
        if let item = item as? StripItem, let collection, let file = collection.item(at: indexPath.item) {
            item.show(file, isVideo: collection.isListedVideo(at: indexPath.item), from: viewer.thumbnailer)
            item.showDownload(viewer.downloads, scale: viewer.interfaceScale)
            item.glows = viewer.settings.glow_effects
            item.isCurrent = indexPath.item == selected
        }
        return item
    }

    /// Each thumbnail's, for the strip's thickness.
    private var itemSize: NSSize {
        let inset = flow.sectionInset
        let side = axis == .vertical ? bounds.width - inset.left - inset.right
            : bounds.height - inset.top - inset.bottom
        return NSSize(width: side, height: axis == .vertical ? (side * 0.75).rounded() : side)
    }
}

/// Passes clicks on and leaves the keyboard to the window.
private final class StripCollectionView: NSCollectionView {
    var onClick: ((Int) -> Void)?

    override var acceptsFirstResponder: Bool { false }

    override func mouseDown(with event: NSEvent) {
        if let path = indexPathForItem(at: convert(event.locationInWindow, from: nil)) { onClick?(path.item) }
    }
}

private final class StripItem: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("file")

    private let glow = GlowView()
    private let tile = ThumbnailView()
    private let badge = NSImageView()
    private var file: MediaItem?
    private var downloadBadge: NSView?
    private var downloadState: Downloads.State?
    /// How many times their normal size the badges are.
    private var scale = 0.0

    var isCurrent = false {
        didSet {
            tile.layer?.borderWidth = isCurrent ? 3 : 0
            tile.setAccessibilitySelected(isCurrent)
            glow.isHidden = !glows || !isCurrent
            // Behind the thumbnails on both sides, so its light falls on neither.
            view.layer?.zPosition = isCurrent ? -1 : 0
        }
    }

    /// Whether the current file's thumbnail has a soft light around it.
    var glows = false {
        didSet { glow.isHidden = !glows || !isCurrent }
    }

    override func loadView() {
        tile.layer?.cornerRadius = 10
        tile.layer?.cornerCurve = .continuous
        tile.layer?.borderColor = NSColor.controlAccentColor.cgColor
        badge.image = NSImage(systemSymbolName: "play.fill", accessibilityDescription: "Video")
        badge.contentTintColor = .white
        badge.shadow = NSShadow()
        badge.shadow?.shadowColor = .black.withAlphaComponent(0.7)
        badge.shadow?.shadowBlurRadius = 3
        badge.wantsLayer = true
        badge.translatesAutoresizingMaskIntoConstraints = false
        tile.addSubview(badge)
        NSLayoutConstraint.activate([
            badge.trailingAnchor.constraint(equalTo: tile.trailingAnchor, constant: -8),
            badge.bottomAnchor.constraint(equalTo: tile.bottomAnchor, constant: -8),
        ])
        tile.setAccessibilityElement(true)
        tile.setAccessibilityRole(.button)
        // Beside the tile rather than on it, as the tile cuts off what is outside it.
        view = NSView()
        view.wantsLayer = true
        for part in [glow, tile] {
            part.autoresizingMask = [.width, .height]
            view.addSubview(part)
        }
    }

    func show(_ file: MediaItem, isVideo: Bool, from thumbnailer: Thumbnailer) {
        guard file != self.file else { return }
        self.file = file
        badge.isHidden = !isVideo
        tile.toolTip = file.longName
        tile.setAccessibilityLabel(file.longName)
        tile.show(file, isVideo: isVideo, from: thumbnailer)
    }

    /// Follows the download of its file, and the size of the interface. The
    /// badge is made for the few tiles that have a download.
    func showDownload(_ downloads: Downloads, scale: Double) {
        let resized = scale != self.scale
        if resized {
            self.scale = scale
            badge.symbolConfiguration = .init(pointSize: 11 * scale, weight: .semibold)
        }
        let state = downloads.state(of: file)
        // Made again, a spinner would start over.
        guard state != downloadState || resized else { return }
        downloadState = state
        downloadBadge?.removeFromSuperview()
        downloadBadge = nil
        guard let state, state.started else { return }
        let badge = NSHostingView(rootView: DownloadBadge(state: state, size: 18 * scale))
        badge.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(badge)
        NSLayoutConstraint.activate([
            badge.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -7),
            badge.topAnchor.constraint(equalTo: view.topAnchor, constant: 7),
        ])
        downloadBadge = badge
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        file = nil
        tile.clear()
    }
}

/// A soft light in the accent color around its edges, with nothing inside them.
private final class GlowView: NSView {
    private let outside = CAShapeLayer()

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        isHidden = true
        let light = NSShadow()
        light.shadowColor = .controlAccentColor.withAlphaComponent(0.8)
        light.shadowBlurRadius = 9
        light.shadowOffset = .zero
        shadow = light
        outside.fillRule = .evenOdd
        layer?.mask = outside
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        let edges = CGPath(roundedRect: bounds, cornerWidth: 10, cornerHeight: 10, transform: nil)
        layer?.shadowPath = edges
        let around = CGMutablePath(rect: bounds.insetBy(dx: -40, dy: -40), transform: nil)
        around.addPath(edges)
        outside.path = around
    }
}

/// An item's thumbnail, filling the view, or an icon if there can't be one.
@MainActor
final class ThumbnailView: NSView {
    private let picture = CALayer()
    /// Stands in for a picture that can't be made.
    private let placeholder = NSImageView()
    private var item: MediaItem?
    private var fetch: Fetch?
    private var job: Operation?

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.backgroundColor = NSColor.white.withAlphaComponent(0.07).cgColor
        picture.contentsGravity = .resizeAspectFill
        picture.minificationFilter = .trilinear
        picture.zPosition = -1
        layer?.addSublayer(picture)
        placeholder.symbolConfiguration = .init(pointSize: 20, weight: .regular)
        placeholder.contentTintColor = .tertiaryLabelColor
        placeholder.translatesAutoresizingMaskIntoConstraints = false
        placeholder.isHidden = true
        addSubview(placeholder)
        NSLayoutConstraint.activate([
            placeholder.centerXAnchor.constraint(equalTo: centerXAnchor),
            placeholder.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ item: MediaItem, isVideo: Bool, from thumbnailer: Thumbnailer) {
        guard item != self.item else { return }
        clear()
        self.item = item
        placeholder.image = NSImage(systemSymbolName: isVideo ? "film" : "photo", accessibilityDescription: nil)
        fetch = Fetch(item, PV_PART_THUMBNAIL) { [weak self] in self?.read(item, from: thumbnailer) }
        read(item, from: thumbnailer)
    }

    /// Shows nothing, and stops what was on its way.
    func clear() {
        job?.cancel()
        fetch = nil
        item = nil
        placeholder.isHidden = true
        setPicture(nil)
    }

    /// Reads the thumbnail's file if it has arrived.
    private func read(_ item: MediaItem, from thumbnailer: Thumbnailer) {
        guard item == self.item, let fetch, !fetch.pending else { return }
        self.fetch = nil
        guard fetch.ready else { return loaded(nil, for: item) }
        let job = BlockOperation()
        job.addExecutionBlock { [weak self, weak job] in
            guard job?.isCancelled == false else { return }
            let thumbnail = fetch.thumbnail(from: thumbnailer, onlyCached: false)
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.loaded(thumbnail, for: item) } }
        }
        self.job = job
        Decoders.thumbnails.addOperation(job)
    }

    private func loaded(_ thumbnail: Picture?, for item: MediaItem) {
        guard item == self.item else { return }
        placeholder.isHidden = thumbnail != nil
        setPicture(thumbnail?.image)
    }

    private func setPicture(_ image: CGImage?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = image
        CATransaction.commit()
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.frame = bounds
        CATransaction.commit()
    }
}
