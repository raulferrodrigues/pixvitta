import AppKit
import CPixvitta

/// The thumbnails of the open collection in a row or a column. Clicking one shows
/// that file, and the one being shown scrolls into view.
@MainActor
final class Filmstrip: NSView, NSCollectionViewDataSource, NSCollectionViewDelegateFlowLayout {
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
        grid.delegate = self
        grid.register(StripItem.self, forItemWithIdentifier: StripItem.identifier)
        grid.onClick = { [weak viewer] index in viewer?.show(index) }
        scroll.documentView = grid
        scroll.drawsBackground = false
        scroll.scrollerStyle = .overlay
        scroll.hasVerticalScroller = axis == .vertical
        scroll.hasHorizontalScroller = axis == .horizontal
        scroll.autohidesScrollers = true
        scroll.autoresizingMask = [.width, .height]
        // The sidebar's safe area keeps the thumbnails clear of the toolbar.
        scroll.automaticallyAdjustsContentInsets = axis == .vertical
        addSubview(scroll)
        setAccessibilityLabel("Filmstrip")
        autoupdate(self) { $0.update() }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        if scroll.frame != bounds {
            scroll.frame = bounds
            flow.invalidateLayout()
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
        guard animated else { return grid.scrollToItems(at: paths, scrollPosition: position) }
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
            item.isCurrent = indexPath.item == selected
        }
        return item
    }

    func collectionView(_ collectionView: NSCollectionView, layout collectionViewLayout: NSCollectionViewLayout,
                        sizeForItemAt indexPath: IndexPath) -> NSSize {
        let inset = flow.sectionInset
        let side = max(20, axis == .vertical ? bounds.width - inset.left - inset.right
                                             : bounds.height - inset.top - inset.bottom)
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

    private let picture = CALayer()
    private let badge = NSImageView()
    /// Stands in for a picture that can't be made.
    private let placeholder = NSImageView()
    private var file: MediaItem?
    private var fetch: Fetch?
    private var job: Operation?

    var isCurrent = false {
        didSet {
            view.layer?.borderWidth = isCurrent ? 3 : 0
            view.setAccessibilitySelected(isCurrent)
        }
    }

    override func loadView() {
        let tile = TileView()
        tile.wantsLayer = true
        tile.layer?.cornerRadius = 10
        tile.layer?.cornerCurve = .continuous
        tile.layer?.masksToBounds = true
        tile.layer?.backgroundColor = NSColor.white.withAlphaComponent(0.07).cgColor
        tile.layer?.borderColor = NSColor.controlAccentColor.cgColor
        picture.contentsGravity = .resizeAspectFill
        picture.minificationFilter = .trilinear
        picture.zPosition = -1
        tile.picture = picture
        tile.layer?.addSublayer(picture)
        placeholder.symbolConfiguration = .init(pointSize: 20, weight: .regular)
        placeholder.contentTintColor = .tertiaryLabelColor
        placeholder.translatesAutoresizingMaskIntoConstraints = false
        tile.addSubview(placeholder)
        badge.image = NSImage(systemSymbolName: "play.fill", accessibilityDescription: "Video")
        badge.symbolConfiguration = .init(pointSize: 11, weight: .semibold)
        badge.contentTintColor = .white
        badge.shadow = NSShadow()
        badge.shadow?.shadowColor = .black.withAlphaComponent(0.7)
        badge.shadow?.shadowBlurRadius = 3
        badge.wantsLayer = true
        badge.translatesAutoresizingMaskIntoConstraints = false
        tile.addSubview(badge)
        NSLayoutConstraint.activate([
            placeholder.centerXAnchor.constraint(equalTo: tile.centerXAnchor),
            placeholder.centerYAnchor.constraint(equalTo: tile.centerYAnchor),
            badge.trailingAnchor.constraint(equalTo: tile.trailingAnchor, constant: -8),
            badge.bottomAnchor.constraint(equalTo: tile.bottomAnchor, constant: -8),
        ])
        tile.setAccessibilityElement(true)
        tile.setAccessibilityRole(.button)
        view = tile
    }

    func show(_ file: MediaItem, isVideo: Bool, from thumbnailer: Thumbnailer) {
        guard file != self.file else { return }
        self.file = file
        job?.cancel()
        badge.isHidden = !isVideo
        placeholder.isHidden = true
        placeholder.image = NSImage(systemSymbolName: isVideo ? "film" : "photo", accessibilityDescription: nil)
        view.toolTip = file.longName
        view.setAccessibilityLabel(file.longName)
        setPicture(nil)
        fetch = Fetch(file, PV_PART_THUMBNAIL) { [weak self] in self?.read(file, from: thumbnailer) }
        read(file, from: thumbnailer)
    }

    /// Reads the thumbnail's file if it has arrived.
    private func read(_ file: MediaItem, from thumbnailer: Thumbnailer) {
        guard file == self.file, let fetch, !fetch.pending else { return }
        self.fetch = nil
        guard fetch.ready else { return loaded(nil, for: file) }
        let job = BlockOperation()
        job.addExecutionBlock { [weak self, weak job] in
            guard job?.isCancelled == false else { return }
            let thumbnail = fetch.thumbnail(from: thumbnailer, onlyCached: false)
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.loaded(thumbnail, for: file) } }
        }
        self.job = job
        Decoders.thumbnails.addOperation(job)
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        job?.cancel()
        fetch = nil
        file = nil
        setPicture(nil)
    }

    private func loaded(_ thumbnail: Picture?, for file: MediaItem) {
        guard file == self.file else { return }
        placeholder.isHidden = thumbnail != nil
        setPicture(thumbnail?.image)
    }

    private func setPicture(_ image: CGImage?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.contents = image
        CATransaction.commit()
    }
}

private final class TileView: NSView {
    var picture: CALayer?

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture?.frame = bounds
        CATransaction.commit()
    }
}
