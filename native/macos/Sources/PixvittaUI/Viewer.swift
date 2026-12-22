import AppKit
import CPixvitta
import Observation

/// The app's state: the open folder, the file being looked at, the settings
/// and the recent folders.
///
/// Folders are read off the main thread. Only the latest one asked for opens;
/// until it does, and if it fails, the one before stays.
@MainActor @Observable
final class Viewer {
    private(set) var settings = pv_settings()
    private(set) var folder: Folder?
    private(set) var index = 0
    /// The file at `index`.
    private(set) var current: MediaFile?
    private(set) var currentIsVideo = false
    /// A folder is being read.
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
    @ObservationIgnored private var reads = 0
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

    var count: Int { folder?.count ?? 0 }

    // MARK: Folders

    /// Opens a folder, or the folder a file is in, at that file.
    func open(_ url: URL) {
        let path = url.path(percentEncoded: false)
        read(opening: path) { library in
            path.withCString { path in
                var out: OpaquePointer?
                return (pv_library_scan(library.handle, path, &out), out)
            }
        }
    }

    /// Reads the open folder again, staying at the current file.
    func refresh() {
        guard let folder else { return }
        let index = index
        read(opening: nil) { library in
            var out: OpaquePointer?
            return (pv_library_rescan(library.handle, folder.handle, index, &out), out)
        }
    }

    /// Where to look for another folder: next to the open or the last one.
    var folderToBrowse: URL? {
        guard let path = folder?.path ?? recentFolders.first else { return nil }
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

    private func read(opening path: String?,
                      _ read: @escaping @Sendable (Library) -> (Int32, OpaquePointer?)) {
        reads += 1
        let id = reads
        loading = true
        let library = library
        Task.detached(priority: .userInitiated) {
            let (status, handle) = read(library)
            let folder = handle.map(Folder.init(taking:))
            await self.readDone(id, folder, status, opening: path)
        }
    }

    private func readDone(_ id: Int, _ folder: Folder?, _ status: Int32, opening path: String?) {
        guard id == reads else { return }
        loading = false
        guard let folder, status == PV_OK else {
            let name = FileManager.default.displayName(atPath: path ?? self.folder?.path ?? "")
            error = switch Int(status) {
            case PV_ERROR_NOT_FOUND: "“\(name)” no longer exists."
            case PV_ERROR_UNSUPPORTED: "“\(name)” is not an image or a video Pixvitta can open."
            default: "“\(name)” could not be opened."
            }
            return
        }
        // A refresh keeps up with moves made while it ran.
        let kept = path == nil ? current.flatMap { folder.index(of: $0.path) } : nil
        pv_library_show(library.handle, folder.handle)
        pv_library_settings(library.handle, &settings)
        self.folder = folder
        select(kept ?? folder.selected)
        error = nil
        readRecentFolders()
        saveSoon()
    }

    private func readRecentFolders() {
        recentFolders = (0..<pv_library_recent_count(library.handle)).compactMap {
            pv_library_recent_path(library.handle, $0).map { String(cString: $0) }
        }
    }

    // MARK: Files

    func show(_ index: Int) {
        guard index != self.index, index >= 0, index < count else { return }
        select(index)
    }

    func step(_ by: Int) { show(stepped(by)) }

    private func select(_ index: Int) {
        self.index = index
        let isVideo = folder?.isVideo(at: index) ?? false
        if isVideo != currentIsVideo { currentIsVideo = isVideo }
        let file = folder?.file(at: index)
        if file != current { current = file }
    }

    /// Whether there is a file `by` steps away.
    func canStep(_ by: Int) -> Bool { stepped(by) != index }

    private func stepped(_ by: Int) -> Int {
        guard count > 0 else { return index }
        let next = index + by
        return settings.wrap_navigation ? (next + count) % count : min(max(next, 0), count - 1)
    }

    /// The images one step away, the next one first.
    var neighbours: [MediaFile] {
        [1, -1].compactMap { by in
            let next = stepped(by)
            guard let folder, next != index, !folder.isListedVideo(at: next) else { return nil }
            return folder.file(at: next)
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

    func copyImage(_ file: MediaFile) {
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
    func copyFile(_ file: MediaFile) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([file.url as NSURL])
    }

    func copyPath(_ file: MediaFile) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(file.path, forType: .string)
    }

    func showInFinder(_ file: MediaFile) {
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
