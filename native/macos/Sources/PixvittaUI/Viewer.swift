import AppKit
import CPixvitta
import Observation

/// The app's state: the open collection, the item being looked at, the
/// settings and the recent folders.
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
    private(set) var error: String?
    /// Paths, newest first.
    private(set) var recentFolders: [String] = []
    /// For this run only.
    var filmstripVisible = true
    /// Starts as the setting says, and is then the video controls' to change.
    var looping = false

    @ObservationIgnored let thumbnailer: Thumbnailer
    @ObservationIgnored private let library: Library
    @ObservationIgnored private var loads = 0
    @ObservationIgnored private var saving: Task<Void, Never>?

    /// Keeps the library and the thumbnails in these folders, which need not
    /// exist.
    init(configDirectory: URL, thumbnailDirectory: URL) {
        library = Library(directory: configDirectory)
        thumbnailer = Thumbnailer(directory: thumbnailDirectory)
        pv_library_settings(library.handle, &settings)
        looping = settings.video_loop
        readRecentFolders()
    }

    var count: Int { collection?.count ?? 0 }

    // MARK: Collections

    /// Opens a folder, or the folder a file is in, at that file.
    func open(_ url: URL) {
        let path = url.path(percentEncoded: false)
        load(opening: path) { library in
            path.withCString { path in
                var out: OpaquePointer?
                return (pv_library_load(library.handle, path, &out), out)
            }
        }
    }

    /// Loads the open collection again, staying at the current item.
    func refresh() {
        guard let collection else { return }
        let index = index
        load(opening: nil) { library in
            var out: OpaquePointer?
            return (pv_library_reload(library.handle, collection.handle, index, &out), out)
        }
    }

    /// Where to look for another folder: next to the open or the last one.
    var folderToBrowse: URL? {
        guard let path = collection?.location ?? recentFolders.first else { return nil }
        let parent = URL(fileURLWithPath: path).deletingLastPathComponent()
        return FileManager.default.fileExists(atPath: parent.path) ? parent : nil
    }

    func forgetRecent(_ path: String) {
        guard let index = recentFolders.firstIndex(of: path) else { return }
        pv_library_forget_recent(library.handle, index)
        readRecentFolders()
        saveSoon()
    }

    func forgetAllRecent() {
        for path in recentFolders { forgetRecent(path) }
    }

    private func load(opening path: String?,
                      _ load: @escaping @Sendable (Library) -> (Int32, OpaquePointer?)) {
        loads += 1
        let id = loads
        loading = true
        let library = library
        Task.detached(priority: .userInitiated) {
            let (status, handle) = load(library)
            let collection = handle.map(Collection.init(taking:))
            await self.loaded(id, collection, status, opening: path)
        }
    }

    private func loaded(_ id: Int, _ collection: Collection?, _ status: Int32, opening path: String?) {
        guard id == loads else { return }
        loading = false
        guard let collection, status == PV_OK else {
            let name = FileManager.default.displayName(atPath: path ?? self.collection?.location ?? "")
            error = switch Int(status) {
            case PV_ERROR_NOT_FOUND: "“\(name)” no longer exists."
            case PV_ERROR_UNSUPPORTED: "“\(name)” is not an image or a video Pixvitta can open."
            default: "“\(name)” could not be opened."
            }
            return
        }
        // A refresh keeps up with moves made while it ran.
        let kept = path == nil ? self.collection.flatMap { collection.index(of: index, in: $0) } : nil
        pv_library_show(library.handle, collection.handle)
        pv_library_settings(library.handle, &settings)
        self.collection = collection
        select(kept ?? collection.selected)
        error = nil
        readRecentFolders()
        saveSoon()
    }

    private func readRecentFolders() {
        recentFolders = (0..<pv_library_recent_count(library.handle)).compactMap {
            pv_library_recent_path(library.handle, $0).map { String(cString: $0) }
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
        let isVideo = collection?.isVideo(at: index) ?? false
        if isVideo != currentIsVideo { currentIsVideo = isVideo }
        let item = collection?.item(at: index)
        if item != current { current = item }
    }

    /// Whether there is an item `by` steps away.
    func canStep(_ by: Int) -> Bool { stepped(by) != index }

    private func stepped(_ by: Int) -> Int {
        guard count > 0 else { return index }
        let next = index + by
        return settings.wrap_navigation ? (next + count) % count : min(max(next, 0), count - 1)
    }

    /// The images one step away, the next one first.
    var neighbours: [MediaItem] {
        [1, -1].compactMap { by in
            let next = stepped(by)
            guard let collection, next != index, !collection.isListedVideo(at: next) else { return nil }
            return collection.item(at: next)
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
        if !settings.lists(like: before) { refresh() }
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

    func copyImage(_ file: MediaItem) {
        Task {
            guard let picture = await Picture.still(of: file) else {
                error = "“\(file.name)” could not be copied."
                return
            }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.writeObjects([NSImage(cgImage: picture.image, size: picture.size)])
        }
    }

    /// Pastes as a file in the Finder and in chat apps.
    func copyFile(_ file: MediaItem) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([file.url as NSURL])
    }

    func copyPath(_ file: MediaItem) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(file.path, forType: .string)
    }

    func showInFinder(_ file: MediaItem) {
        NSWorkspace.shared.activateFileViewerSelecting([file.url])
    }

    func dismissError() { error = nil }
}

/// The core's library. Scans use it off the main thread; everything else is
/// the viewer's.
private final class Library: @unchecked Sendable {
    let handle: OpaquePointer

    init(directory: URL) { handle = pv_library_open(directory.path(percentEncoded: false)) }
    deinit { pv_library_close(handle) }
}
