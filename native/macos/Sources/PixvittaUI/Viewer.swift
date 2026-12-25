import AppKit
import CPixvitta
import Observation

/// The app's state: the open collection, the item being looked at, the
/// settings and the recent sources.
///
/// Collections are loaded off the main thread. Only the latest one asked for opens;
/// until it does, and if it fails, the one before stays.
@MainActor @Observable
final class Viewer {
    private(set) var settings = pv_settings()
    private(set) var collection: Collection?
    private(set) var index = 0
    /// The item at `index`.
    private(set) var current: MediaItem?
    private(set) var currentIsVideo = false
    /// A collection is being loaded.
    private(set) var loading = false
    /// Why the last thing asked for didn't work, until dismissed or the next
    /// one works.
    private(set) var error: String? {
        didSet { signInNeeded = false }
    }
    /// The error is that the source needs an account. Signing in opens it.
    private(set) var signInNeeded = false
    /// Something to say that isn't an error, for a moment.
    private(set) var notice: String?
    /// There is an account for ExHentai.
    private(set) var signedIn = false
    /// A site refused a request for coming too soon. Nothing is requested any
    /// more, so the app has to quit.
    private(set) var rateLimited = false
    /// Pinned mixes first, then the newest.
    private(set) var recents: [Recent] = []
    private(set) var downloads = Downloads()
    /// For this run only.
    var filmstripVisible = true
    var sourcesVisible = false
    /// The mix whose name is being edited.
    var renamingMix: UInt64?
    /// Starts as the setting says, and is then the video controls' to change.
    var looping = false

    @ObservationIgnored let thumbnailer: Thumbnailer
    @ObservationIgnored private let library: Library
    @ObservationIgnored private var loads = 0
    /// What the latest load opens: a location, or "mix " and its ID. Nil for a
    /// refresh or an added source.
    @ObservationIgnored private var opening: String?
    /// The settings for the order of the files changed while something loads.
    @ObservationIgnored private var listAgain = false
    /// Something in the open collection was opened before the user signed in,
    /// and gets nothing more until it is loaded again. That waits for what is
    /// loading.
    @ObservationIgnored private var outdated = false
    /// How often the user signed in, to tell what was loading before.
    @ObservationIgnored private var sessions = 0
    /// Adds what needed the account, once that is done.
    @ObservationIgnored private var addNext: (() -> Void)?
    @ObservationIgnored private var saving: Task<Void, Never>?
    /// Tries again what needs the account.
    @ObservationIgnored private var refused: (() -> Void)?
    @ObservationIgnored private var noticeEnds: Task<Void, Never>?
    /// Asks whether a mix of some sources may be replaced, and calls back if
    /// so. It can be opened again if it is saved.
    @ObservationIgnored var askToReplace: ((_ title: String, _ count: Int, _ saved: Bool, _ go: @escaping () -> Void) -> Void)?
    /// What is to be copied, until it arrives.
    @ObservationIgnored private var copied: Fetch?

    /// Keeps the library, and the thumbnails and files from the web, in these
    /// folders, which need not exist. `webLock` is the file that lets one app
    /// at a time use the web. The first time, the library starts with what the
    /// Electron app has in its own folder.
    init(configDirectory: URL, thumbnailCache: URL, webCache: URL, webLock: URL, electronDirectory: URL) {
        library = Library(directory: configDirectory, webCache: webCache, webLock: webLock,
                          electronDirectory: electronDirectory)
        thumbnailer = Thumbnailer(directory: thumbnailCache)
        pv_library_settings(library.handle, &settings)
        looping = settings.video_loop
        signedIn = pv_library_signed_in(library.handle)
        readRecents()
        library.onWakeup = { [weak self] in
            guard let self else { return }
            rateLimited = pv_library_rate_limited(library.handle)
            downloads = Downloads(of: library.handle)
        }
    }

    /// Call it before quitting. Nothing is requested any more, so no load
    /// waits for a site.
    func shutDown() {
        pv_library_halt(library.handle)
        save()
    }

    var count: Int { collection?.count ?? 0 }

    // MARK: Collections

    /// What a load is of, for when it fails.
    private struct Request {
        /// What the user calls it.
        var name: String
        var isFromWeb = false
        var isMix = false
        /// It is the open collection, changed or as it is now, so the current
        /// item stays.
        var again = false
        /// It loads all of the open collection again, not only its folders.
        var refreshes = false
        /// The user didn't ask for it, so what the interface says stays.
        var quiet = false
        /// The source it adds to the open collection. Nil for anything else.
        var adds: String?
        /// Called once it has been added, or was there already.
        var added: (() -> Void)?
    }

    /// Opens a folder, or the folder a file is in, at that file. For what
    /// comes from the system: it replaces a mix without asking.
    func open(_ url: URL) { open(location: url.path(percentEncoded: false)) }

    /// Opens the first of these that can be opened.
    func open(_ urls: [URL]) {
        let locations = urls.map { $0.path(percentEncoded: false) }
        let paths = locations.joined(separator: "\n")
        guard let first = locations.first, !loading || paths != opening else { return }
        load(request(for: first)) { library in
            var out: OpaquePointer?
            let status = pv_library_load(library.handle, first, &out)
            for location in locations.dropFirst() where out == nil { pv_library_load(library.handle, location, &out) }
            return (out == nil ? status : Int32(PV_OK), out)
        }
        opening = paths
    }

    // These ask before they replace a mix.

    func openChosen(_ urls: [URL]) { replacing { [weak self] in self?.open(urls) } }

    func open(_ recent: Recent) {
        replacing { [weak self] in
            guard let self else { return }
            guard recent.isMix else { return open(location: recent.location) }
            let mix = "mix \(recent.mix)"
            guard !loading || mix != opening else { return }
            load(Request(name: recent.title, isMix: true)) { library in
                var out: OpaquePointer?
                return (pv_library_load_mix(library.handle, recent.mix, &out), out)
            }
            opening = mix
        }
    }

    /// Opens what was typed or pasted as an address, and nothing else.
    func openAddress(_ text: String) {
        let address = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !address.isEmpty else { return }
        if isAddress(address) {
            replacing { [weak self] in self?.open(location: address) }
        } else {
            error = webProblem(Int32(PV_ERROR_INVALID_LOCATION))
        }
    }

    private func replacing(_ open: @escaping () -> Void) {
        guard let collection, collection.sources.count > 1, let askToReplace else { return open() }
        let saved = recents.contains { $0.isMix && isOpen($0) }
        askToReplace(collection.title, collection.sources.count, saved, open)
    }

    private func request(for location: String) -> Request {
        isAddress(location) ? Request(name: location, isFromWeb: true)
            : Request(name: FileManager.default.displayName(atPath: location))
    }

    private func open(location: String) {
        // Asked for twice in a row, such as with a double click, it loads once.
        guard !loading || location != opening else { return }
        load(request(for: location)) { library in
            var out: OpaquePointer?
            return (pv_library_load(library.handle, location, &out), out)
        }
        opening = location
    }

    /// Adds a source to the open collection, by its address or whole path, or
    /// opens it if there is none. `added` is called unless that fails.
    func add(_ text: String, added: (() -> Void)? = nil) {
        let location = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !location.isEmpty else { return }
        guard isAddress(location) || location.hasPrefix("/") else {
            error = "Enter an address, or the whole path of a folder."
            return
        }
        guard let collection else { return open(location: location) }
        // One at a time, as it adds to what is open now.
        guard !loading else { return }
        startAdding(location, to: collection, added: added)
    }

    /// The same, in place of what is being loaded.
    private func startAdding(_ location: String, to collection: Collection, added: (() -> Void)?) {
        let index = index
        var request = request(for: location)
        request.again = true
        request.adds = location
        request.added = added
        load(request) { library in
            var out: OpaquePointer?
            return (pv_library_add(library.handle, collection.handle, index, location, &out), out)
        }
    }

    func add(_ recent: Recent) { add(recent.location) }

    /// Takes one of several sources out.
    func removeSource(at source: Int) {
        guard !loading, let collection,
              let rest = pv_collection_without(collection.handle, source, index).map(Collection.init(taking:))
        else { return }
        // What was said, and what signing in would try again, was about the
        // collection as it was.
        error = nil
        notice = nil
        show(rest, at: rest.selected)
    }

    /// The open collection's page, in the browser.
    func openOrigin() {
        if let collection, collection.origin != nil, let url = collection.location.flatMap(URL.init(string:)) {
            NSWorkspace.shared.open(url)
        }
    }

    /// Takes the values of two cookies of the E-Hentai forums. False if they
    /// can't be. It goes on with what needed them, and loads the open
    /// collection again if something in it is from ExHentai.
    func signIn(memberID: String, passHash: String) -> Bool {
        guard pv_library_sign_in(library.handle, memberID, passHash) == PV_OK else { return false }
        signedIn = true
        sessions += 1
        let sources = collection?.sources ?? []
        outdated = outdated || sources.contains { $0.location.hasPrefix("https://exhentai.org/") }
        if signInNeeded {
            error = nil
            refused?()
        }
        if outdated { refresh() }
        return true
    }

    func signOut() {
        pv_library_sign_out(library.handle)
        signedIn = false
    }

    /// Loads the open collection again, staying at the current item.
    func refresh() { reload(onlyFolders: false) }

    private func reload(onlyFolders: Bool, quiet: Bool = false) {
        guard let collection else { return }
        // One request after another would go out while Command-R is held. A
        // new order of the files waits for what is loading.
        guard !loading else {
            listAgain = listAgain || onlyFolders
            return
        }
        let index = index
        let request = Request(name: collection.title, isFromWeb: collection.origin != nil,
                              isMix: collection.sources.count > 1, again: true, refreshes: !onlyFolders,
                              quiet: onlyFolders || quiet)
        load(request) { library in
            var out: OpaquePointer?
            return (pv_library_reload(library.handle, collection.handle, index, onlyFolders, &out), out)
        }
    }

    /// Where to look for another folder: next to the open or the last one.
    var folderToBrowse: URL? {
        let open = collection?.sources.last { !$0.isFromWeb }?.location
        guard let path = open ?? recents.first(where: { !$0.isFromWeb && !$0.isMix })?.location else { return nil }
        let parent = URL(fileURLWithPath: path).deletingLastPathComponent()
        return FileManager.default.fileExists(atPath: parent.path) ? parent : nil
    }

    // MARK: Recent sources and mixes

    /// It is the open mix, or a source of what is open.
    func isOpen(_ recent: Recent) -> Bool {
        guard let collection else { return false }
        return recent.isMix ? recent.mix == collection.mix : collection.sources.contains { $0.location == recent.location }
    }

    func pin(_ mix: Recent, _ pinned: Bool) {
        pv_library_pin_mix(library.handle, mix.mix, pinned)
        readRecents()
        saveSoon()
    }

    /// An empty name goes back to one made from its sources'.
    func rename(_ mix: Recent, to name: String) {
        pv_library_rename_mix(library.handle, mix.mix, name)
        readRecents()
        saveSoon()
    }

    func forgetRecent(_ recent: Recent) {
        guard let index = recents.firstIndex(of: recent) else { return }
        pv_library_forget_recent(library.handle, index)
        readRecents()
        saveSoon()
    }

    /// All but the pinned mixes.
    func forgetAllRecent() {
        for recent in recents where !recent.pinned { forgetRecent(recent) }
    }

    private func load(_ request: Request, _ load: @escaping @Sendable (Library) -> (Int32, OpaquePointer?)) {
        loads += 1
        opening = nil
        if !request.again { addNext = nil }
        let id = loads
        let session = sessions
        loading = true
        if !request.quiet { notice = nil }
        let library = library
        let retry = { [weak self] () -> Void in
            guard let self else { return }
            guard let location = request.adds, let open = self.collection else {
                return request.again ? refresh() : self.load(request, load)
            }
            // What is open first, if that has to be loaded again too.
            guard !outdated else {
                addNext = refused
                return
            }
            // To what is open by then. A new order of the files that is still
            // loading is asked for again afterwards.
            listAgain = listAgain || loading
            startAdding(location, to: open, added: request.added)
        }
        Task {
            let (collection, status) = await Task.detached(priority: .userInitiated) {
                let (status, handle) = load(library)
                return (handle.map(Collection.init(taking:)), status)
            }.value
            guard id == loads else { return }
            loading = false
            // Something else is open now, or this was done with the latest
            // sign-in. An account the site didn't take wouldn't get the open
            // collection either.
            if (status == PV_OK && !request.again)
                || (session == sessions && (request.refreshes || status == PV_ERROR_SIGN_IN_REQUIRED)) {
                outdated = false
            }
            if let collection, status == PV_OK {
                // Keeps up with moves made while it ran.
                let kept = request.again ? self.collection.flatMap { collection.index(of: self.index, in: $0) } : nil
                show(collection, at: kept ?? collection.selected)
                if !request.quiet { error = nil }
                request.added?()
            } else if status == PV_ERROR_ALREADY_THERE {
                error = nil
                say("That source is already in the mix.")
                request.added?()
            } else if status != PV_ERROR_HALTED {
                // After a halt, the rate limit's own message says it all.
                refused = retry
                error = problem(request, status)
                signInNeeded = status == PV_ERROR_SIGN_IN_REQUIRED
            }
            // What the user asked for and didn't get is still said then.
            if outdated {
                reload(onlyFolders: false, quiet: status != PV_OK && !request.refreshes)
            } else if let add = addNext {
                addNext = nil
                add()
            }
            if listAgain {
                listAgain = false
                if self.collection?.canSort == true { reload(onlyFolders: true) }
            }
        }
    }

    private func show(_ collection: Collection, at index: Int) {
        let before = self.collection
        self.collection = collection
        collection.signInNeeded = { [weak self] in self?.askToSignIn() }
        collection.replace(before, at: index)
        select(index)
        pv_library_show(library.handle, collection.handle)
        pv_library_settings(library.handle, &settings)
        readRecents()
        saveSoon()
    }

    /// An item of the open collection needs it.
    private func askToSignIn() {
        // It may have been asked already, for something else to open.
        guard !signInNeeded else { return }
        refused = { [weak self] in self?.refresh() }
        error = webProblem(Int32(PV_ERROR_SIGN_IN_REQUIRED))
        signInNeeded = true
    }

    private func say(_ text: String) {
        notice = text
        noticeEnds?.cancel()
        noticeEnds = Task {
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled { notice = nil }
        }
    }

    private func problem(_ request: Request, _ status: Int32) -> String {
        if request.isFromWeb || status == PV_ERROR_SIGN_IN_REQUIRED { return webProblem(status) }
        if request.isMix {
            return status == PV_ERROR_NO_MEDIA ? "No source of “\(request.name)” has any images or videos."
                : "No source of “\(request.name)” could be opened."
        }
        return switch Int(status) {
        case PV_ERROR_NOT_FOUND: "“\(request.name)” no longer exists."
        case PV_ERROR_UNSUPPORTED: "“\(request.name)” is not an image or a video Pixvitta can open."
        default: "“\(request.name)” could not be opened."
        }
    }

    /// Why a source couldn't be loaded the last time.
    func problem(of source: Source) -> String? {
        guard source.failed else { return nil }
        if source.isFromWeb { return webProblem(source.status) }
        return source.status == PV_ERROR_NOT_FOUND ? "This folder no longer exists." : "This folder could not be opened."
    }

    private func readRecents() {
        recents = (0..<pv_library_recent_count(library.handle)).compactMap { index in
            var recent = pv_recent()
            guard pv_library_recent(library.handle, index, &recent) == PV_OK else { return nil }
            return Recent(recent)
        }
    }

    private func isAddress(_ location: String) -> Bool {
        ["https://", "http://"].contains { location.lowercased().hasPrefix($0) }
    }

    private func webProblem(_ status: Int32) -> String {
        switch Int(status) {
        case PV_ERROR_INVALID_LOCATION: "Enter a complete supported address."
        case PV_ERROR_UNSUPPORTED_LOCATION: "Pixvitta can’t open addresses of that site."
        case PV_ERROR_NOT_FOUND: "There is nothing at that address."
        case PV_ERROR_RATE_LIMITED: "The site asked Pixvitta to slow down. Try again shortly."
        case PV_ERROR_SIGN_IN_REQUIRED: "Sign in to open this source."
        case PV_ERROR_INVALID_RESPONSE: "The site returned an unexpected response."
        case PV_ERROR_NO_MEDIA: "There are no supported images or videos at that address."
        case PV_ERROR_BUSY: "Another copy of Pixvitta is using the web. Quit it first."
        default: "Could not reach the site. Check your connection and try again."
        }
    }

    // MARK: Items

    func show(_ index: Int) {
        guard index != self.index, index >= 0, index < count else { return }
        select(index)
    }

    func step(_ by: Int) { show(stepped(by)) }

    private func select(_ index: Int) {
        self.index = index
        collection?.select(index)
        let isVideo = collection?.isVideo(at: index) ?? false
        if isVideo != currentIsVideo { currentIsVideo = isVideo }
        let item = collection?.item(at: index)
        // The same item of a new collection is fetched from that one.
        if item != current || item?.collection !== current?.collection { current = item }
    }

    /// Whether there is an item `by` steps away.
    func canStep(_ by: Int) -> Bool { stepped(by) != index }

    private func stepped(_ by: Int) -> Int {
        guard count > 0 else { return index }
        let next = index + by
        return settings.wrap_navigation ? (next + count) % count : min(max(next, 0), count - 1)
    }

    /// The images one step away, the next one first. Not one from the web at
    /// the other end: it is more likely a wasted request.
    var neighbours: [MediaItem] {
        [1, -1].compactMap { by in
            let next = stepped(by)
            guard let collection, next != index, !collection.isListedVideo(at: next),
                  let item = collection.item(at: next), !item.isFromWeb || abs(next - index) == 1 else { return nil }
            return item
        }
    }

    // MARK: Settings

    /// Changes a setting. The core also decides what the open folder
    /// remembers.
    func change<Value: Equatable>(_ setting: WritableKeyPath<pv_settings, Value>, to value: Value) {
        guard settings[keyPath: setting] != value else { return }
        let before = settings
        var changed = settings
        changed[keyPath: setting] = value
        pv_library_change_settings(library.handle, &changed)
        pv_library_settings(library.handle, &settings)
        if before.video_loop != settings.video_loop { looping = settings.video_loop }
        saveSoon()
        if !settings.lists(like: before), collection?.canSort == true { reload(onlyFolders: true) }
    }

    /// Groups changes made close together, such as a drag on the volume.
    private func saveSoon() {
        saving?.cancel()
        saving = Task {
            try? await Task.sleep(for: .milliseconds(250))
            if !Task.isCancelled { save() }
        }
    }

    /// Call it before quitting.
    func save() {
        saving?.cancel()
        let status = pv_library_save(library.handle)
        if status != PV_OK {
            NSLog("Could not save the settings: %s", pv_error_string(status))
        }
    }

    // MARK: Downloads

    private var downloadsFolder: String {
        FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask)[0].path(percentEncoded: false)
    }

    /// Saves an item from the web in the Downloads folder.
    func download(_ item: MediaItem) {
        pv_library_download(library.handle, item.collection.handle, item.index, downloadsFolder)
    }

    /// Saves all of the open collection, in a folder of its own there.
    func downloadAll() {
        if let collection { pv_library_download_all(library.handle, collection.handle, downloadsFolder) }
    }

    // MARK: Sharing

    /// Copies what `use` makes of a part of an item. One from the web is copied
    /// once it has arrived, unless another is asked for by then.
    private func copy(_ item: MediaItem, _ part: pv_part,
                      _ use: @escaping @MainActor (Fetch) async -> (any NSPasteboardWriting)?) {
        let arrived: @MainActor @Sendable () -> Void = { [weak self] in
            guard let self, let fetch = copied, !fetch.pending else { return }
            copied = nil
            Task {
                guard fetch.ready, let copy = await use(fetch) else {
                    self.error = "“\(item.name)” could not be copied."
                    return
                }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.writeObjects([copy])
            }
        }
        copied = Fetch(item, part, done: arrived)
        arrived()
    }

    func copyImage(_ item: MediaItem) {
        copy(item, PV_PART_COPY) { file in
            await Picture.still(from: file).map { NSImage(cgImage: $0.image, size: $0.size) }
        }
    }

    /// Pastes as a file in the Finder and in chat apps.
    func copyFile(_ item: MediaItem) {
        copy(item, PV_PART_COPY) { file in file.namedPath.map { NSURL(fileURLWithPath: $0) } }
    }

    /// The address of the item's own file on the web.
    func copyLink(_ item: MediaItem) { copy(item, PV_PART_LINK) { $0.path as NSString } }

    // These two are for files in a folder.

    func copyPath(_ file: MediaItem) {
        guard let path = file.path else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(path, forType: .string)
    }

    func showInFinder(_ file: MediaItem) {
        if let path = file.path { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
    }

    func dismissError() {
        error = nil
        notice = nil
    }
}

/// A source or a mix opened before.
struct Recent: Hashable {
    let title: String
    /// A folder's path, or an address. Empty for a mix.
    let location: String
    let isFromWeb: Bool
    /// 0 for a source.
    let mix: UInt64
    let pinned: Bool
    /// What tells it apart: where a source is, or what a mix is made of.
    let detail: String

    var isMix: Bool { mix != 0 }
    /// The same after it was pinned or renamed.
    var key: String { isMix ? String(mix) : location }
    var symbol: String { isMix ? "square.stack.3d.up" : isFromWeb ? "globe" : "folder" }

    init(_ recent: pv_recent) {
        mix = recent.mix
        pinned = recent.pinned
        isFromWeb = recent.web
        location = recent.location.map { String(cString: $0) } ?? ""
        let isFolder = recent.mix == 0 && !recent.web
        title = isFolder ? FileManager.default.displayName(atPath: location) : String(cString: recent.title)
        detail = recent.mix != 0 ? "\(recent.source_count) sources · \(String(cString: recent.sources))"
            : isFolder ? (location as NSString).abbreviatingWithTildeInPath : location
    }
}

/// The core's library. Loads use it off the main thread; everything else is
/// the viewer's.
private final class Library: @unchecked Sendable {
    let handle: OpaquePointer
    /// Called when `pv_library_rate_limited` or the downloads have changed.
    @MainActor var onWakeup: (() -> Void)?

    init(directory: URL, webCache: URL, webLock: URL, electronDirectory: URL) {
        handle = pv_library_open(directory.path(percentEncoded: false), webCache.path(percentEncoded: false),
                                 webLock.path(percentEncoded: false), electronDirectory.path(percentEncoded: false))
        pv_library_set_wakeup_callback(handle, { @Sendable context in
            // On the core's thread. Closing the library waits for this.
            let library = Unmanaged<Library>.fromOpaque(context!).takeUnretainedValue()
            DispatchQueue.main.async { [weak library] in MainActor.assumeIsolated { library?.onWakeup?() } }
        }, Unmanaged.passUnretained(self).toOpaque())
    }

    deinit { pv_library_close(handle) }
}
