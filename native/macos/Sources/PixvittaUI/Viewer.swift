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
    /// There is an account for ExHentai.
    private(set) var signedIn = false
    /// A site refused a request for coming too soon. Nothing is requested any
    /// more, so the app has to quit.
    private(set) var rateLimited = false
    /// Newest first.
    private(set) var recents: [Recent] = []
    /// For this run only.
    var filmstripVisible = true
    /// Starts as the setting says, and is then the video controls' to change.
    var looping = false

    @ObservationIgnored let thumbnailer: Thumbnailer
    @ObservationIgnored private let library: Library
    @ObservationIgnored private var loads = 0
    /// What the latest load opens. Nil for a refresh.
    @ObservationIgnored private var opening: String?
    @ObservationIgnored private var saving: Task<Void, Never>?
    /// What needs the account. Nil for the open collection.
    @ObservationIgnored private var refused: String?
    /// The file of an image to copy, until it arrives.
    @ObservationIgnored private var copied: Fetch?

    /// Keeps the library, and the thumbnails and files from the web, in these
    /// folders, which need not exist.
    init(configDirectory: URL, cacheDirectory: URL) {
        library = Library(directory: configDirectory, webCache: cacheDirectory.appending(path: "web"))
        thumbnailer = Thumbnailer(directory: cacheDirectory.appending(path: "thumbnails"))
        pv_library_settings(library.handle, &settings)
        looping = settings.video_loop
        signedIn = pv_library_signed_in(library.handle)
        readRecents()
        library.onWakeup = { [weak self] in
            guard let self else { return }
            rateLimited = pv_library_rate_limited(library.handle)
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

    /// Opens a folder, or the folder a file is in, at that file.
    func open(_ url: URL) { open(location: url.path(percentEncoded: false)) }

    func open(_ recent: Recent) { open(location: recent.location) }

    /// Opens what was typed or pasted as an address, and nothing else.
    func openAddress(_ text: String) {
        let address = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !address.isEmpty else { return }
        if isAddress(address) {
            open(location: address)
        } else {
            error = webError(Int32(PV_ERROR_INVALID_LOCATION))
        }
    }

    private func open(location: String) {
        // Asked for twice in a row, such as with a double click, it loads once.
        guard !loading || location != opening else { return }
        load(opening: location) { library in
            location.withCString { location in
                var out: OpaquePointer?
                return (pv_library_load(library.handle, location, &out), out)
            }
        }
    }

    /// The open collection's page, in the browser.
    func openOrigin() {
        if let collection, collection.isFromWeb, let url = URL(string: collection.location) {
            NSWorkspace.shared.open(url)
        }
    }

    /// Takes the values of two cookies of the E-Hentai forums. False if they
    /// can't be.
    func signIn(memberID: String, passHash: String) -> Bool {
        guard pv_library_sign_in(library.handle, memberID, passHash) == PV_OK else { return false }
        signedIn = true
        if signInNeeded {
            error = nil
            if let refused { open(location: refused) } else { refresh() }
        }
        return true
    }

    func signOut() {
        pv_library_sign_out(library.handle)
        signedIn = false
    }

    /// Loads the open collection again, staying at the current item.
    func refresh() {
        // One request after another would go out while Command-R is held.
        guard let collection, !(loading && collection.isFromWeb) else { return }
        let index = index
        load(opening: nil) { library in
            var out: OpaquePointer?
            return (pv_library_reload(library.handle, collection.handle, index, false, &out), out)
        }
    }

    /// Where to look for another folder: next to the open or the last one.
    var folderToBrowse: URL? {
        let open = collection.flatMap { $0.isFromWeb ? nil : $0.location }
        guard let path = open ?? recents.first(where: { !$0.isFromWeb })?.location else { return nil }
        let parent = URL(fileURLWithPath: path).deletingLastPathComponent()
        return FileManager.default.fileExists(atPath: parent.path) ? parent : nil
    }

    func forgetRecent(_ recent: Recent) {
        guard let index = recents.firstIndex(of: recent) else { return }
        pv_library_forget_recent(library.handle, index)
        readRecents()
        saveSoon()
    }

    func forgetAllRecent() {
        for recent in recents { forgetRecent(recent) }
    }

    private func load(opening location: String?,
                      _ load: @escaping @Sendable (Library) -> (Int32, OpaquePointer?)) {
        loads += 1
        opening = location
        let id = loads
        loading = true
        let library = library
        Task.detached(priority: .userInitiated) {
            let (status, handle) = load(library)
            let collection = handle.map(Collection.init(taking:))
            await self.loaded(id, collection, status, opening: location)
        }
    }

    private func loaded(_ id: Int, _ collection: Collection?, _ status: Int32, opening location: String?) {
        guard id == loads else { return }
        loading = false
        guard let collection, status == PV_OK else {
            let failed = location ?? self.collection?.location ?? ""
            if isAddress(failed) {
                // After a halt, the rate limit's own message says it all.
                if status == PV_ERROR_HALTED { return }
                refused = location
                error = webError(status)
                signInNeeded = status == PV_ERROR_SIGN_IN_REQUIRED
                return
            }
            let name = FileManager.default.displayName(atPath: failed)
            error = switch Int(status) {
            case PV_ERROR_NOT_FOUND: "“\(name)” no longer exists."
            case PV_ERROR_UNSUPPORTED: "“\(name)” is not an image or a video Pixvitta can open."
            default: "“\(name)” could not be opened."
            }
            return
        }
        // A refresh keeps up with moves made while it ran.
        let before = self.collection
        let kept = location == nil ? before.flatMap { collection.index(of: index, in: $0) } : nil
        self.collection = collection
        collection.signInNeeded = { [weak self] in self?.askToSignIn() }
        select(kept ?? collection.selected)
        // After the new one, so a request that both want goes on. Views may
        // keep the old one for a while longer.
        before?.select(nil)
        pv_library_show(library.handle, collection.handle)
        pv_library_settings(library.handle, &settings)
        error = nil
        readRecents()
        saveSoon()
    }

    /// An item of the open collection needs it.
    private func askToSignIn() {
        // It may have been asked already, for something else to open.
        guard !signInNeeded else { return }
        refused = nil
        error = webError(Int32(PV_ERROR_SIGN_IN_REQUIRED))
        signInNeeded = true
    }

    private func readRecents() {
        recents = (0..<pv_library_recent_count(library.handle)).compactMap { index in
            var recent = pv_recent()
            guard pv_library_recent(library.handle, index, &recent) == PV_OK else { return nil }
            let location = String(cString: recent.location)
            return Recent(location: location, isFromWeb: recent.web,
                          title: recent.web ? String(cString: recent.title)
                                            : FileManager.default.displayName(atPath: location))
        }
    }

    private func isAddress(_ location: String) -> Bool {
        ["https://", "http://"].contains { location.lowercased().hasPrefix($0) }
    }

    private func webError(_ status: Int32) -> String {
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
        if !settings.lists(like: before), collection?.isFromWeb == false { refresh() }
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

    // MARK: Sharing

    /// One from the web is copied once it has arrived, unless another is
    /// asked for by then.
    func copyImage(_ file: MediaItem) {
        copied = Fetch(file, PV_PART_MEDIA) { [weak self] in self?.imageArrived(file) }
        imageArrived(file)
    }

    private func imageArrived(_ file: MediaItem) {
        guard let fetch = copied, !fetch.pending else { return }
        copied = nil
        Task {
            guard let picture = await Picture.still(from: fetch) else {
                error = "“\(file.name)” could not be copied."
                return
            }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.writeObjects([NSImage(cgImage: picture.image, size: picture.size)])
        }
    }

    // These three are for files in a folder.

    /// Pastes as a file in the Finder and in chat apps.
    func copyFile(_ file: MediaItem) {
        guard let path = file.path else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([URL(fileURLWithPath: path) as NSURL])
    }

    func copyPath(_ file: MediaItem) {
        guard let path = file.path else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(path, forType: .string)
    }

    func showInFinder(_ file: MediaItem) {
        if let path = file.path { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
    }

    func dismissError() { error = nil }
}

/// A source opened before.
struct Recent: Hashable {
    /// A folder's path, or an address.
    let location: String
    let isFromWeb: Bool
    let title: String

    var shownLocation: String { isFromWeb ? location : (location as NSString).abbreviatingWithTildeInPath }
    var symbol: String { isFromWeb ? "globe" : "folder" }
}

/// The core's library. Loads use it off the main thread; everything else is
/// the viewer's.
private final class Library: @unchecked Sendable {
    let handle: OpaquePointer
    /// Called when `pv_library_rate_limited` has changed.
    @MainActor var onWakeup: (() -> Void)?

    init(directory: URL, webCache: URL) {
        handle = pv_library_open(directory.path(percentEncoded: false), webCache.path(percentEncoded: false))
        pv_library_set_wakeup_callback(handle, { @Sendable context in
            // On the core's thread. Closing the library waits for this.
            let library = Unmanaged<Library>.fromOpaque(context!).takeUnretainedValue()
            DispatchQueue.main.async { [weak library] in MainActor.assumeIsolated { library?.onWakeup?() } }
        }, Unmanaged.passUnretained(self).toOpaque())
    }

    deinit { pv_library_close(handle) }
}
