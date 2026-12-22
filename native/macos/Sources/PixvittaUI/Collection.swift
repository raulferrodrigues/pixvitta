import CPixvitta
import Foundation

/// One item of a collection. An item whose file has changed is another one.
struct MediaItem: Hashable, Sendable {
    let id: UInt64
    /// Nil for one from the web. `Fetch` gets the file of either.
    let path: String?
    let collection: Collection
    let index: Int

    var isFromWeb: Bool { path == nil }
    /// Asks the file system about a file, so only for what shows it.
    var name: String { path.map(FileManager.default.displayName(atPath:)) ?? collection.name(at: index) }

    static func == (left: Self, right: Self) -> Bool { left.id == right.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// The media items of a source when it was loaded, from the core. It doesn't
/// follow changes there.
final class Collection: @unchecked Sendable {
    let handle: OpaquePointer
    let count: Int
    /// Called when an item on screen can't be had without signing in again.
    @MainActor var signInNeeded: (() -> Void)?

    /// Takes over the core's collection and releases it at the end.
    init(taking handle: OpaquePointer) {
        self.handle = handle
        count = pv_collection_count(handle)
    }

    deinit { pv_collection_release(handle) }

    /// The folder's path, or the address of its page.
    var location: String { String(cString: pv_collection_location(handle)) }
    var title: String {
        isFromWeb ? String(cString: pv_collection_title(handle)) : FileManager.default.displayName(atPath: location)
    }
    /// The site it is from and how much is there. Nil for a folder.
    var origin: String? { pv_collection_origin(handle).map { String(cString: $0) } }
    var isFromWeb: Bool { pv_collection_origin(handle) != nil }
    /// The item to show first.
    var selected: Int { pv_collection_selected(handle) }

    func item(at index: Int) -> MediaItem? {
        guard index >= 0, index < count else { return nil }
        return MediaItem(id: pv_collection_id(handle, index),
                         path: pv_collection_path(handle, index).map { String(cString: $0) },
                         collection: self, index: index)
    }

    fileprivate func name(at index: Int) -> String {
        pv_collection_name(handle, index).map { String(cString: $0) } ?? ""
    }

    /// May read the file's header, so ask when about to show it.
    func isVideo(at index: Int) -> Bool {
        index >= 0 && pv_collection_kind(handle, index) == Int32(PV_MEDIA_VIDEO.rawValue)
    }

    /// As far as it is known without reading the file. For lists.
    func isListedVideo(at index: Int) -> Bool {
        index >= 0 && pv_collection_listed_kind(handle, index) == Int32(PV_MEDIA_VIDEO.rawValue)
    }

    /// Says which item is on screen, or that none is any more. A source on the
    /// web fetches it first, and then what is around it.
    func select(_ index: Int?) { pv_collection_select(handle, index ?? count) }

    /// Where an item of a collection loaded earlier is in this one.
    func index(of index: Int, in before: Collection) -> Int? {
        let index = pv_collection_find_same(handle, before.handle, index)
        return index < 0 ? nil : index
    }
}
