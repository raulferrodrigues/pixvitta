import CPixvitta
import Foundation

/// One file of a folder. Two versions of a file with the same path differ.
struct MediaFile: Hashable, Sendable {
    let path: String
    let stamp: UInt64

    var url: URL { URL(fileURLWithPath: path) }
    var name: String { FileManager.default.displayName(atPath: path) }
}

/// The files of a folder when it was read, from the core. It doesn't follow
/// changes on disk.
final class Folder: @unchecked Sendable {
    let handle: OpaquePointer
    let count: Int

    /// Takes over the core's folder and releases it at the end.
    init(taking handle: OpaquePointer) {
        self.handle = handle
        count = pv_folder_count(handle)
    }

    deinit { pv_folder_release(handle) }

    var path: String { String(cString: pv_folder_location(handle)) }
    var name: String { FileManager.default.displayName(atPath: path) }
    /// The file to show first.
    var selected: Int { pv_folder_selected(handle) }

    func file(at index: Int) -> MediaFile? {
        guard index >= 0, let path = pv_folder_path(handle, index) else { return nil }
        return MediaFile(path: String(cString: path), stamp: pv_folder_stamp(handle, index))
    }

    /// May read the file's header, so ask when about to show it.
    func isVideo(at index: Int) -> Bool {
        index >= 0 && pv_folder_kind(handle, index) == Int32(PV_MEDIA_VIDEO.rawValue)
    }

    /// As far as it is known without reading the file. For lists.
    func isListedVideo(at index: Int) -> Bool {
        index >= 0 && pv_folder_listed_kind(handle, index) == Int32(PV_MEDIA_VIDEO.rawValue)
    }

    func index(of path: String) -> Int? {
        (0..<count).first { path == String(cString: pv_folder_path(handle, $0)) }
    }
}
