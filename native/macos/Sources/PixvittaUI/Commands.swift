import AppKit
import CPixvitta

/// What the menus and the toolbar do. At the end of the responder chain, so
/// anything in the app can send it an action.
@MainActor
final class Commands: NSResponder, NSMenuItemValidation, NSToolbarItemValidation, NSMenuDelegate {
    private let viewer: Viewer
    private let player: Player
    private let updates: Updates
    /// Set by the app once there is a window.
    weak var window: MainWindow?
    private lazy var settingsWindow = makeSettingsWindow()
    private lazy var shortcutsWindow = makeShortcutsWindow()

    private var signInWindow: SignInWindow?

    init(viewer: Viewer, player: Player, updates: Updates) {
        self.viewer = viewer
        self.player = player
        self.updates = updates
        super.init()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    // Made here because the compiler warns about these views in a property's
    // initial value.
    private func makeSettingsWindow() -> SmallWindow {
        SmallWindow(title: "Settings", content: SettingsView(viewer: viewer, updates: updates).followingInterfaceZoom(ofWindowFor: viewer))
    }

    private func makeShortcutsWindow() -> SmallWindow {
        SmallWindow(title: "Keyboard Shortcuts", content: ShortcutsView().followingInterfaceZoom(ofWindowFor: viewer), closingKey: "?")
    }

    // MARK: Actions

    @objc func openFolder() { pickFolder("Open") { [viewer] in viewer.openChosen([$0]) } }
    @objc func addFolder() { pickFolder("Add") { [viewer] in viewer.add($0.path(percentEncoded: false)) } }

    private func pickFolder(_ prompt: String, then: @escaping (URL) -> Void) {
        guard let window else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = true
        panel.allowedContentTypes = [.folder, .image, .movie]
        panel.directoryURL = viewer.folderToBrowse
        panel.prompt = prompt
        panel.beginSheetModal(for: window) { response in
            // It can still be there, and a question can't be asked on top of it.
            panel.orderOut(nil)
            if response == .OK, let url = panel.url { then(url) }
        }
    }

    /// Asks before a mix is replaced by what the user opens.
    func askToReplace(mix: String, count: Int, saved: Bool, go: @escaping () -> Void) {
        guard let window else { return go() }
        let alert = NSAlert()
        alert.messageText = "Replace the mix?"
        alert.informativeText = "This closes \(mix), a mix of \(count) sources. "
            + (saved ? "It stays in your recent sources, so you can open it again."
                     : "It is not saved, so it cannot be opened again.")
        alert.addButton(withTitle: "Replace")
        alert.addButton(withTitle: "Keep the Mix").keyEquivalent = "\u{1b}"
        alert.beginSheetModal(for: window.attachedSheet ?? window) { response in
            if response == .alertFirstButtonReturn { go() }
        }
    }

    @objc func openRecent(_ item: NSMenuItem) {
        if let recent = item.representedObject as? Recent { viewer.open(recent) }
    }

    @objc func openAddress() {
        guard let window, window.attachedSheet == nil else { return }
        viewer.dismissError()
        let sheet = AddressSheet(viewer: viewer) { [weak window] in
            if let window, let sheet = window.attachedSheet { window.endSheet(sheet) }
        }
        window.beginSheet(SmallWindow(title: "Open from the Web", content: sheet.followingInterfaceZoom(ofWindowFor: viewer)))
    }

    /// Shows the window to sign in to ExHentai with, or the one already open.
    @objc func signIn() {
        if signInWindow?.isVisible != true { signInWindow = SignInWindow(viewer: viewer) }
        signInWindow?.makeKeyAndOrderFront(nil)
    }

    @objc func openOrigin() { viewer.openOrigin() }

    @objc func clearRecent() { viewer.forgetAllRecent() }
    @objc func refresh() { viewer.refresh() }
    @objc func showNext() { viewer.step(1) }
    @objc func showPrevious() { viewer.step(-1) }

    @objc func setOrder(_ item: NSMenuItem) {
        if let order = FileOrder(rawValue: Int32(item.tag)) { viewer.change(\.order, to: order) }
    }

    @objc func toggleReverse() { viewer.change(\.reverse_file_order, to: !viewer.settings.reverse_file_order) }

    @objc func setLayout(_ item: NSMenuItem) {
        if let layout = Layout(rawValue: Int32(item.tag)) { viewer.change(\.arrangement, to: layout) }
    }

    @objc func setMediaSize(_ item: NSMenuItem) {
        if let size = MediaSize(rawValue: Int32(item.tag)) { viewer.change(\.size, to: size) }
    }

    @objc func toggleContinuous() { viewer.change(\.continuous, to: !viewer.settings.continuous) }
    @objc func toggleUnobtrusive() { viewer.change(\.auto_hide_controls, to: !viewer.settings.auto_hide_controls) }
    @objc func toggleSources() { viewer.sourcesVisible.toggle() }
    @objc func toggleFilmstrip() { viewer.filmstripVisible.toggle() }
    @objc func zoomIn() { window?.stage.zoom(1) }
    @objc func zoomOut() { window?.stage.zoom(-1) }
    @objc func resetZoom() { window?.stage.resetZoom() }
    @objc func enlargeInterface() { viewer.change(\.interface_zoom, to: viewer.settings.interface_zoom + 1) }
    @objc func shrinkInterface() { viewer.change(\.interface_zoom, to: viewer.settings.interface_zoom - 1) }
    @objc func resetInterfaceZoom() { viewer.change(\.interface_zoom, to: 0) }
    @objc func togglePlayback() { window?.stage.togglePlayback() }
    @objc func seekBack() { window?.stage.seek(by: -5) }
    @objc func seekForward() { window?.stage.seek(by: 5) }
    @objc func toggleLoop() { viewer.looping.toggle() }
    @objc func toggleMute() { viewer.change(\.video_muted, to: !viewer.settings.video_muted) }
    @objc func checkForUpdates() { updates.check() }
    @objc func showSettings() { settingsWindow.show() }
    @objc func showShortcuts() { shortcutsWindow.show() }

    /// From a file's own menu, which carries the file, or for the current one.
    private func file(_ sender: Any?) -> MediaItem? {
        (sender as? NSMenuItem)?.representedObject as? MediaItem ?? viewer.current
    }

    /// The Edit menu's Copy, while no text has the focus.
    @objc func copy(_ sender: Any?) {
        if viewer.currentIsVideo { copyFile(sender) } else { copyImage(sender) }
    }

    @objc func copyImage(_ sender: Any?) { file(sender).map(viewer.copyImage) }
    @objc func copyFile(_ sender: Any?) { file(sender).map(viewer.copyFile) }
    @objc func copyPath(_ sender: Any?) { file(sender).map(viewer.copyPath) }
    @objc func copyLink(_ sender: Any?) { file(sender).map(viewer.copyLink) }
    @objc func download(_ sender: Any?) {
        // Each repeat of a held Cmd+S would save another copy.
        if let event = NSApp.currentEvent, event.type == .keyDown, event.isARepeat { return }
        file(sender).map(viewer.download)
    }
    @objc func downloadAll() { viewer.downloadAll() }
    @objc func showDownloads() { window?.showDownloads() }
    @objc func showInFinder(_ sender: Any?) { file(sender).map(viewer.showInFinder) }

    // MARK: What can be done now

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        // A file's own menu only has what it can do.
        if item.representedObject is MediaItem { return true }
        let settings = viewer.settings
        let checked: Bool? = switch item.action {
        case #selector(setOrder): item.tag == Int(settings.order.rawValue)
        case #selector(toggleReverse): settings.reverse_file_order
        case #selector(setLayout): item.tag == Int(settings.arrangement.rawValue)
        case #selector(setMediaSize): item.tag == Int(settings.size.rawValue)
        case #selector(toggleContinuous): settings.continuous
        case #selector(toggleUnobtrusive): settings.auto_hide_controls
        case #selector(toggleLoop): viewer.looping
        case #selector(toggleMute): settings.video_muted
        default: nil
        }
        if let checked { item.state = checked ? .on : .off }
        if item.action == #selector(toggleFilmstrip) {
            item.title = viewer.filmstripVisible ? "Hide Filmstrip" : "Show Filmstrip"
        }
        if item.action == #selector(toggleSources) {
            item.title = viewer.sourcesVisible ? "Hide Sources" : "Show Sources"
        }
        if item.action == #selector(togglePlayback) { item.title = player.paused ? "Play" : "Pause" }
        return item.action.map(canDo) ?? true
    }

    func validateToolbarItem(_ item: NSToolbarItem) -> Bool { item.action.map(canDo) ?? true }

    func canDo(_ action: Selector) -> Bool {
        let hasFiles = viewer.count > 0
        return switch action {
        case #selector(showNext): hasFiles && viewer.canStep(1)
        case #selector(showPrevious): hasFiles && viewer.canStep(-1)
        case #selector(refresh), #selector(toggleSources): viewer.collection != nil
        case #selector(clearRecent): viewer.recents.contains { !$0.pinned }
        case #selector(checkForUpdates): updates.canCheck
        case #selector(openOrigin): viewer.collection?.origin != nil
        case #selector(setOrder), #selector(toggleReverse): viewer.collection?.canSort != false
        case #selector(zoomIn), #selector(zoomOut), #selector(resetZoom):
            hasFiles && (viewer.settings.continuous || !viewer.currentIsVideo)
        case #selector(togglePlayback), #selector(seekBack), #selector(seekForward):
            hasFiles && viewer.currentIsVideo && !player.failed
        case #selector(toggleFilmstrip), #selector(copy(_:)), #selector(copyImage), #selector(copyFile): hasFiles
        case #selector(download): canDownload
        case #selector(downloadAll): viewer.collection?.canDownloadAll == true && !viewer.downloads.wholeCollection
        case #selector(copyPath), #selector(showInFinder): viewer.current?.isFromWeb == false
        default: true
        }
    }

    private var canDownload: Bool {
        guard viewer.current?.isFromWeb == true else { return false }
        let state = viewer.downloads.state(of: viewer.current)
        return state != .queued && state != .active
    }

    // MARK: Menus

    private func item(_ title: String, _ action: Selector?, _ key: String = "",
                      _ modifiers: NSEvent.ModifierFlags = .command, symbol: String? = nil, tag: Int32 = 0) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        item.tag = Int(tag)
        item.image = symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }
        return item
    }

    private func menu(_ title: String, _ parts: [NSMenuItem]...) -> NSMenu {
        let menu = NSMenu(title: title)
        for item in parts.joined() { menu.addItem(item) }
        return menu
    }

    private func submenu(_ title: String, _ menu: NSMenu, symbol: String? = nil) -> NSMenuItem {
        let item = item(title, nil, symbol: symbol)
        item.submenu = menu
        return item
    }

    /// Another key for the item above it: where the plus is, and whether it takes
    /// Shift, depends on the keyboard.
    private func alternative(_ item: NSMenuItem) -> NSMenuItem {
        item.isHidden = true
        item.allowsKeyEquivalentWhenHidden = true
        return item
    }

    /// One that works from every window, as they all follow the interface's size.
    private func interfaceItem(_ title: String, _ action: Selector, _ key: String) -> NSMenuItem {
        let item = item(title, action, key, [.command, .shift])
        item.target = self
        return item
    }

    /// The orders a folder's files can be in.
    func orderMenu() -> NSMenu {
        let orders = FileOrder.allCases.map { item($0.title, #selector(setOrder), tag: $0.rawValue) }
        return menu("Sort By", orders, [.separator(), item("Reverse Order", #selector(toggleReverse))])
    }

    /// The choices about how things look, for the toolbar.
    func viewMenu() -> NSMenu {
        menu("View Options",
             [.sectionHeader(title: "Layout")], layoutItems(suffix: ""),
             [.sectionHeader(title: "Media Size")], mediaSizeItems(),
             [.separator(), item("Unobtrusive Controls", #selector(toggleUnobtrusive)),
              .separator(), item("Settings…", #selector(showSettings), symbol: "gear")])
    }

    private func layoutItems(suffix: String) -> [NSMenuItem] {
        Layout.allCases.map { item($0.title + suffix, #selector(setLayout), tag: $0.rawValue) }
    }

    private func mediaSizeItems() -> [NSMenuItem] {
        MediaSize.allCases.map { item($0.title, #selector(setMediaSize), tag: $0.rawValue) }
    }

    /// The menu of a file, for a click on it.
    func fileMenu(for file: MediaItem, isVideo: Bool) -> NSMenu {
        let copy = (isVideo ? [] : [item("Copy Image", #selector(copyImage), symbol: "photo.on.rectangle")])
            + [item("Copy File", #selector(copyFile), symbol: "doc.on.doc")]
        let items = file.isFromWeb
            ? [item("Download File", #selector(download), symbol: "arrow.down.circle"), .separator()] + copy
                + [item("Copy Media URL", #selector(copyLink), symbol: "link")]
            : copy + [
                item("Copy Path", #selector(copyPath), symbol: "link"),
                .separator(),
                item("Show in Finder", #selector(showInFinder), symbol: "folder"),
            ]
        for item in items { item.representedObject = file }
        return menu(file.name, items)
    }

    /// Opens a folder or an address, or what was opened before. Its items
    /// follow the recent sources.
    func recentMenu(withOpen: Bool) -> NSMenu {
        let menu = RecentMenu(title: "Open Recent")
        menu.withOpen = withOpen
        menu.delegate = self
        menuNeedsUpdate(menu)
        return menu
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        guard let menu = menu as? RecentMenu else { return }
        menu.removeAllItems()
        if menu.withOpen {
            menu.addItem(item("Open…", #selector(openFolder)))
            menu.addItem(item("Open from the Web…", #selector(openAddress)))
            menu.addItem(.separator())
        }
        for recent in viewer.recents {
            let item = item(recent.title, #selector(openRecent), symbol: recent.symbol)
            item.representedObject = recent
            item.toolTip = recent.detail
            menu.addItem(item)
        }
        if !viewer.recents.isEmpty { menu.addItem(.separator()) }
        menu.addItem(item("Clear Menu", #selector(clearRecent)))
    }

    func mainMenu() -> NSMenu {
        let services = NSMenu(title: "Services")
        let windows = menu("Window", [
            item("Minimize", #selector(NSWindow.performMiniaturize), "m"),
            item("Zoom", #selector(NSWindow.performZoom)),
            .separator(),
            item("Bring All to Front", #selector(NSApplication.arrangeInFront)),
        ])
        let help = menu("Help", [item("Keyboard Shortcuts", #selector(showShortcuts), symbol: "keyboard")])
        NSApp.servicesMenu = services
        NSApp.windowsMenu = windows
        NSApp.helpMenu = help
        let menus: [NSMenu] = [
            menu("Pixvitta", [
                item("About Pixvitta", #selector(NSApplication.orderFrontStandardAboutPanel(_:))),
                item("Check for Updates…", #selector(checkForUpdates)),
                .separator(),
                item("Settings…", #selector(showSettings), ",", symbol: "gear"),
                .separator(),
                submenu("Services", services),
                .separator(),
                item("Hide Pixvitta", #selector(NSApplication.hide), "h"),
                item("Hide Others", #selector(NSApplication.hideOtherApplications), "h", [.command, .option]),
                item("Show All", #selector(NSApplication.unhideAllApplications)),
                .separator(),
                item("Quit Pixvitta", #selector(NSApplication.terminate), "q"),
            ]),
            menu("File", [
                item("Open…", #selector(openFolder), "o", symbol: "folder"),
                item("Open from the Web…", #selector(openAddress), "o", [.command, .option], symbol: "globe"),
                submenu("Open Recent", recentMenu(withOpen: false), symbol: "clock"),
                .separator(),
                item("Add Folder…", #selector(addFolder), "o", [.command, .shift], symbol: "folder.badge.plus"),
                item("Refresh", #selector(refresh), "r", symbol: "arrow.clockwise"),
                item("Open in Browser", #selector(openOrigin), symbol: "safari"),
                item("Show in Finder", #selector(showInFinder), "r", [.command, .shift], symbol: "finder"),
                .separator(),
                item("Download", #selector(download), "s", symbol: "arrow.down.circle"),
                item("Download All", #selector(downloadAll), symbol: "square.and.arrow.down.on.square"),
                .separator(),
                item("Close", #selector(NSWindow.performClose), "w"),
            ]),
            menu("Edit", [
                item("Cut", #selector(NSText.cut(_:)), "x"),
                item("Copy", #selector(NSText.copy(_:)), "c"),
                item("Paste", #selector(NSText.paste(_:)), "v"),
                item("Select All", #selector(NSText.selectAll(_:)), "a"),
                .separator(),
                item("Copy File", #selector(copyFile), "c", [.command, .shift], symbol: "doc.on.doc"),
                item("Copy Path", #selector(copyPath), "c", [.command, .option], symbol: "link"),
            ]),
            menu("View", layoutItems(suffix: " Layout"), [
                .separator(),
                item("Continuous Scroll", #selector(toggleContinuous), "e"),
                item("Unobtrusive Controls", #selector(toggleUnobtrusive), "u"),
                item("Hide Filmstrip", #selector(toggleFilmstrip), "s", [.command, .control]),
                item("Show Sources", #selector(toggleSources), "b"),
                .separator(),
                submenu("Sort By", orderMenu(), symbol: "arrow.up.arrow.down"),
                submenu("Media Size", menu("Media Size", mediaSizeItems()), symbol: "aspectratio"),
                .separator(),
                item("Zoom In", #selector(zoomIn), "+", symbol: "plus.magnifyingglass"),
                alternative(item("Zoom In", #selector(zoomIn), "=")),
                item("Zoom Out", #selector(zoomOut), "-", symbol: "minus.magnifyingglass"),
                item("Reset Zoom", #selector(resetZoom), "0", symbol: "1.magnifyingglass"),
                .separator(),
                interfaceItem("Larger Interface", #selector(enlargeInterface), "="),
                alternative(interfaceItem("Larger Interface", #selector(enlargeInterface), "+")),
                interfaceItem("Smaller Interface", #selector(shrinkInterface), "-"),
                interfaceItem("Normal Interface Size", #selector(resetInterfaceZoom), "0"),
                .separator(),
                item("Enter Full Screen", #selector(NSWindow.toggleFullScreen), "f", [.command, .control]),
            ]),
            menu("Go", [
                item("Next File", #selector(showNext), "]", symbol: "chevron.right"),
                item("Previous File", #selector(showPrevious), "[", symbol: "chevron.left"),
            ]),
            menu("Playback", [
                item("Play", #selector(togglePlayback), "p", symbol: "playpause"),
                item("Back 5 Seconds", #selector(seekBack), "j", symbol: "gobackward.5"),
                item("Forward 5 Seconds", #selector(seekForward), "l", symbol: "goforward.5"),
                .separator(),
                item("Loop", #selector(toggleLoop), symbol: "repeat"),
                item("Mute", #selector(toggleMute), symbol: "speaker.slash"),
            ]),
            windows,
            help,
        ]
        return menu("", menus.map { submenu($0.title, $0) })
    }
}

private final class RecentMenu: NSMenu {
    var withOpen = false
}
