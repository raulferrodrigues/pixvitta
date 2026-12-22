import AppKit
import SwiftUI

/// The viewer's window: the filmstrip in a sidebar, or not, the stage under a
/// toolbar, and the sources in an inspector.
@MainActor
final class MainWindow: NSWindow, NSWindowDelegate, NSToolbarDelegate, NSPopoverDelegate {
    let stage: Stage

    private let viewer: Viewer
    private let commands: Commands
    private let updates: Updates
    private let split = NSSplitViewController()
    private let sidebar: NSSplitViewItem
    private let inspector: NSSplitViewItem
    private var controlsShown = true
    /// What the widths of the filmstrip and the sources are for.
    private var stripScale: Double
    private var sourcesScale: Double
    private var downloadsPopover: NSPopover?
    /// What the stage asked for last.
    private var controlsWanted = true

    init(viewer: Viewer, player: Player, commands: Commands, updates: Updates) {
        self.viewer = viewer
        self.commands = commands
        self.updates = updates
        stripScale = max(1, viewer.interfaceScale)
        sourcesScale = viewer.interfaceScale
        stage = Stage(viewer: viewer, player: player, updates: updates)
        let strip = NSViewController()
        strip.view = Filmstrip(viewer: viewer, axis: .vertical)
        sidebar = NSSplitViewItem(sidebarWithViewController: strip)
        inspector = NSSplitViewItem(inspectorWithViewController: NSHostingController(rootView:
            SourcesPanel(viewer: viewer).followingInterfaceZoom(of: viewer, needing: CGSize(width: 240, height: 1))))
        super.init(contentRect: CGRect(x: 0, y: 0, width: 1180, height: 760),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
        backgroundColor = NSColor(srgbRed: 0x10 / 255, green: 0x12 / 255, blue: 0x14 / 255, alpha: 1)

        // The filmstrip command does it, so the menus always know.
        sidebar.canCollapse = false
        // As for the filmstrip.
        inspector.canCollapse = false
        inspector.isCollapsed = true
        split.splitView.autosaveName = "Filmstrip"
        let content = NSViewController()
        content.view = stage
        split.addSplitViewItem(sidebar)
        let middle = NSSplitViewItem(viewController: content)
        // What the sides leave of the smallest window.
        middle.minimumThickness = 80
        split.addSplitViewItem(middle)
        split.addSplitViewItem(inspector)
        contentViewController = split
        setContentSize(CGSize(width: 1180, height: 760))
        minSize = CGSize(width: 640, height: 420)
        center()
        setFrameAutosaveName("Main")

        let toolbar = NSToolbar(identifier: "main")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = false
        self.toolbar = toolbar
        toolbarStyle = .unified
        titlebarSeparatorStyle = .none

        delegate = self
        nextResponder = commands
        stage.fileMenu = { [commands] file, isVideo in commands.fileMenu(for: file, isVideo: isVideo) }
        stage.onToolbarShown = { [weak self] shown in self?.showControls(shown) }
        stage.follow(split.view)
        initialFirstResponder = stage
        makeFirstResponder(stage)
        autoupdate(self) { $0.followViewer() }
    }

    /// The sides grow and shrink with what is in them, once they are open. They
    /// never need more than the smallest window has.
    private func followInterfaceZoom() {
        let scale = viewer.interfaceScale
        // Room for the window's buttons and the filmstrip's, at any size.
        let stripScale = max(1, scale)
        let strip = sidebar.viewController.view.frame.width * stripScale / self.stripScale
        let sources = inspector.viewController.view.frame.width * scale / sourcesScale
        sidebar.minimumThickness = min(168 * stripScale, 250)
        sidebar.maximumThickness = 320 * stripScale
        inspector.minimumThickness = min(240 * scale, 300)
        inspector.maximumThickness = 380 * scale
        if stripScale != self.stripScale, !sidebar.isCollapsed {
            split.splitView.setPosition(strip, ofDividerAt: 0)
            self.stripScale = stripScale
        }
        if scale != sourcesScale, !inspector.isCollapsed {
            split.splitView.setPosition(split.splitView.bounds.width - sources, ofDividerAt: 1)
            sourcesScale = scale
        }
    }

    private func followViewer() {
        let hasFiles = viewer.count > 0
        title = viewer.current?.name ?? viewer.collection?.title ?? "Pixvitta"
        let source = [viewer.collection?.source(of: viewer.index)?.title, viewer.collection?.title, viewer.collection?.origin].compactMap(\.self).joined(separator: " — ")
        subtitle = hasFiles ? "\(source) — \(viewer.index + 1) of \(viewer.count)" : ""
        toolbar?.isVisible = viewer.collection != nil
        titleVisibility = viewer.collection != nil ? .visible : .hidden
        // The column scrolls under a toolbar that stays, which then needs a
        // background. Over the media, the stage shades what is under it.
        titlebarAppearsTransparent = !(viewer.settings.continuous && hasFiles) || viewer.settings.auto_hide_controls
            || viewer.settings.arrangement == .immersive
        let collapsed = !(hasFiles && viewer.filmstripVisible && viewer.settings.arrangement == .classic)
        if sidebar.isCollapsed != collapsed { sidebar.isCollapsed = collapsed }
        let withoutSources = !(viewer.sourcesVisible && viewer.collection != nil)
        if inspector.isCollapsed != withoutSources { inspector.isCollapsed = withoutSources }
        followInterfaceZoom()
        if let item = toolbarItem(.sources) {
            let sources = viewer.collection?.sources ?? []
            let failed = sources.filter(\.failed).count
            item.badge = failed > 0 ? .text("!") : sources.count > 1 ? .count(sources.count) : nil
            item.toolTip = "Sources" + (sources.count > 1 ? " (\(sources.count))" : "") + (failed > 0 ? ", \(failed) failed" : "")
        }
        let continuous = viewer.settings.continuous
        if let item = toolbarItem(.continuous) {
            item.image = NSImage(systemSymbolName: continuous ? "rectangle.grid.1x2.fill" : "rectangle.grid.1x2",
                                 accessibilityDescription: "Continuous Scroll")
        }
        // The settings are in this menu.
        toolbarItem(.view)?.badge = updates.found == nil ? nil : .count(1)
        followDownloads()
        toolbar?.validateVisibleItems()
    }

    private func followDownloads() {
        let (collection, downloads) = (viewer.collection, viewer.downloads)
        if let item = toolbarItem(.download) {
            // Not in a mix that has a folder too, as it would come and go with
            // the items.
            item.isHidden = collection?.canSort != false
            let state = downloads.state(of: viewer.current)
            item.toolTip = state?.title ?? "Download"
            item.image = NSImage(systemSymbolName: state == .complete ? "checkmark.circle"
                : state == .failed ? "exclamationmark.circle" : "arrow.down.circle", accessibilityDescription: "Download")
        }
        toolbarItem(.downloadAll)?.isHidden = collection?.canDownloadAll != true
        toolbarItem(.downloads)?.isHidden = downloads.entries.isEmpty
        if downloads.entries.isEmpty { downloadsPopover?.close() }
    }

    /// Lists the downloads under their button, or closes the list.
    func showDownloads() {
        if let popover = downloadsPopover, popover.isShown { return popover.close() }
        guard let item = toolbarItem(.downloads), !item.isHidden else { return }
        let popover = NSPopover()
        popover.contentViewController = NSHostingController(rootView: DownloadsList(viewer: viewer).followingInterfaceZoom(ofWindowFor: viewer))
        popover.behavior = .transient
        popover.delegate = self
        popover.show(relativeTo: item)
        downloadsPopover = popover
    }

    private func toolbarItem(_ identifier: NSToolbarItem.Identifier) -> NSToolbarItem? {
        toolbar?.items.first { $0.itemIdentifier == identifier }
    }

    func popoverDidClose(_ notification: Notification) { showControls(controlsWanted) }

    /// Fades the title bar and the toolbar with it, once no list hangs from
    /// it. In full screen the system hides them.
    private func showControls(_ shown: Bool) {
        controlsWanted = shown
        let shown = shown || styleMask.contains(.fullScreen) || downloadsPopover?.isShown == true
        guard shown != controlsShown, let bar = standardWindowButton(.closeButton)?.superview?.superview else { return }
        controlsShown = shown
        bar.fade(to: shown ? 1 : 0)
    }

    func window(_ window: NSWindow,
                willUseFullScreenPresentationOptions options: NSApplication.PresentationOptions = [])
        -> NSApplication.PresentationOptions {
        viewer.settings.auto_hide_controls ? options.union(.autoHideToolbar) : options
    }

    /// Even while a small window, such as the settings, is still open.
    func windowWillClose(_ notification: Notification) { NSApp.terminate(nil) }

    func windowWillEnterFullScreen(_ notification: Notification) {
        showControls(true)
        stage.fullScreenWillChange()
    }
    func windowWillExitFullScreen(_ notification: Notification) { stage.fullScreenWillChange() }
    func windowDidEnterFullScreen(_ notification: Notification) { stage.fullScreenChanged(to: true) }
    func windowDidExitFullScreen(_ notification: Notification) { stage.fullScreenChanged(to: false) }

    // MARK: Toolbar

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        // The list of downloads comes and goes, so it is where it moves no
        // other button from under the pointer.
        [.filmstrip, .sidebarTrackingSeparator, .step, .downloads, .flexibleSpace, .download, .downloadAll, .open, .order, .continuous, .view, .sources]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
                 willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        switch identifier {
        case .filmstrip:
            return button(identifier, "Filmstrip", "sidebar.left", #selector(Commands.toggleFilmstrip))
        case .step:
            let group = NSToolbarItemGroup(itemIdentifier: identifier)
            group.subitems = [
                button(.previous, "Previous", "chevron.left", #selector(Commands.showPrevious)),
                button(.next, "Next", "chevron.right", #selector(Commands.showNext)),
            ]
            group.label = "Previous and Next"
            group.isNavigational = true
            return group
        case .download: return button(identifier, "Download", "arrow.down.circle", #selector(Commands.download))
        case .downloadAll:
            return button(identifier, "Download All", "square.and.arrow.down.on.square", #selector(Commands.downloadAll))
        case .downloads:
            let item = button(identifier, "Downloads", "list.bullet.circle", #selector(Commands.showDownloads))
            item.isNavigational = true
            return item
        case .open: return menu(identifier, "Open", "folder", commands.recentMenu(withOpen: true))
        case .order: return menu(identifier, "Sort", "arrow.up.arrow.down", commands.orderMenu())
        case .continuous:
            return button(identifier, "Continuous Scroll", "rectangle.grid.1x2", #selector(Commands.toggleContinuous))
        case .sources:
            return button(identifier, "Sources", "square.stack.3d.up", #selector(Commands.toggleSources))
        case .view: return menu(identifier, "View Options", "slider.horizontal.3", commands.viewMenu())
        default: return nil
        }
    }

    private func button(_ identifier: NSToolbarItem.Identifier, _ title: String, _ symbol: String,
                        _ action: Selector) -> NSToolbarItem {
        let item = NSToolbarItem(itemIdentifier: identifier)
        describe(item, title, symbol)
        item.target = commands
        item.action = action
        item.isBordered = true
        return item
    }

    private func menu(_ identifier: NSToolbarItem.Identifier, _ title: String, _ symbol: String,
                      _ menu: NSMenu) -> NSToolbarItem {
        let item = NSMenuToolbarItem(itemIdentifier: identifier)
        describe(item, title, symbol)
        item.menu = menu
        item.showsIndicator = false
        item.isBordered = true
        return item
    }

    private func describe(_ item: NSToolbarItem, _ title: String, _ symbol: String) {
        item.label = title
        item.toolTip = title
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
    }
}

private extension NSToolbarItem.Identifier {
    static let filmstrip = Self("filmstrip")
    static let step = Self("step")
    static let previous = Self("previous")
    static let next = Self("next")
    static let download = Self("download")
    static let downloadAll = Self("downloadAll")
    static let downloads = Self("downloads")
    static let open = Self("open")
    static let order = Self("order")
    static let continuous = Self("continuous")
    static let view = Self("view")
    static let sources = Self("sources")
}

/// A window of its content's size, for the settings and the shortcuts.
@MainActor
final class SmallWindow: NSWindow, NSWindowDelegate {
    /// What closes it besides Escape.
    private let closingKey: String?

    init(title: String, content: some View, closingKey: String? = nil) {
        self.closingKey = closingKey
        super.init(contentRect: .zero, styleMask: [.titled, .closable], backing: .buffered, defer: false)
        contentViewController = NSHostingController(rootView: content)
        self.title = title
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
        delegate = self
    }

    /// Stays on the screen when what is in it grows.
    func windowDidResize(_ notification: Notification) {
        guard sheetParent == nil, let room = screen?.visibleFrame, !room.contains(frame) else { return }
        setFrameOrigin(CGPoint(x: max(room.minX, min(frame.minX, room.maxX - frame.width)),
                               y: max(room.minY, min(frame.minY, room.maxY - frame.height))))
    }

    func show() {
        if !isVisible {
            contentView?.layoutSubtreeIfNeeded()
            center()
        }
        makeKeyAndOrderFront(nil)
    }

    override func keyDown(with event: NSEvent) {
        guard closingKey != nil, event.characters == closingKey else { return super.keyDown(with: event) }
        if !event.isARepeat { close() }
    }

    override func cancelOperation(_ sender: Any?) { performClose(sender) }
}
