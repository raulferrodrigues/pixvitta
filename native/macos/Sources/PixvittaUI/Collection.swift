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
    /// With the source it is from, in a mix.
    var longName: String { collection.source(of: index).map { "\(name) · \($0.title)" } ?? name }

    static func == (left: Self, right: Self) -> Bool { left.id == right.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// One of the sources of a collection.
struct Source: Sendable {
    let title: String
    /// A folder's path, or an address.
    let location: String
    let isFromWeb: Bool
    /// The site it is from and how much is there. Nil for a folder.
    let origin: String?
    /// Of its items.
    let count: Int
    /// Why it couldn't be loaded the last time, or `PV_OK`.
    let status: Int32

    var failed: Bool { status != PV_OK }
    var needsSignIn: Bool { status == PV_ERROR_SIGN_IN_REQUIRED }

    init(_ source: pv_source) {
        location = String(cString: source.location)
        isFromWeb = source.web
        title = source.web ? String(cString: source.title) : FileManager.default.displayName(atPath: location)
        origin = source.origin.map { String(cString: $0) }
        count = source.count
        status = source.error
    }
}

/// The media items of one or more sources when they were loaded, from the
/// core. It doesn't follow changes there.
final class Collection: @unchecked Sendable {
    let handle: OpaquePointer
    let count: Int
    /// Called when an item on screen can't be had without signing in again.
    @MainActor var signInNeeded: (() -> Void)?
    /// More than one for a mix.
    let sources: [Source]
    /// What the core's collection belongs to, if it isn't this.
    private let owner: AnyObject?

    /// Takes over the core's collection and releases it at the end.
    convenience init(taking handle: OpaquePointer) { self.init(handle, of: nil) }

    /// Uses a collection that belongs to something else of the core's, which
    /// `owner` releases when it goes.
    init(_ handle: OpaquePointer, of owner: AnyObject?) {
        self.handle = handle
        self.owner = owner
        count = pv_collection_count(handle)
        sources = (0..<pv_collection_source_count(handle)).compactMap { index in
            var source = pv_source()
            return pv_collection_source(handle, index, &source) == PV_OK ? Source(source) : nil
        }
    }

    deinit { if owner == nil { pv_collection_release(handle) } }

    /// The folder's path, or the address of its page. Nil for a mix.
    var location: String? { pv_collection_location(handle).map { String(cString: $0) } }
    var title: String { sources.count == 1 ? sources[0].title : String(cString: pv_collection_title(handle)) }
    /// The mix it is among the recent ones. 0 if it isn't one.
    var mix: UInt64 { pv_collection_mix(handle) }
    /// The site it is from and how much is there. Nil for a folder and a mix.
    var origin: String? { pv_collection_origin(handle).map { String(cString: $0) } }
    /// Whether it has files from a folder, which are in the order the settings
    /// say.
    var canSort: Bool { pv_collection_can_sort(handle) }
    /// Whether all of it can be saved.
    var canDownloadAll: Bool { pv_collection_can_download_all(handle) }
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

    /// Says which item is on screen. A source on the web fetches it first, and
    /// then what is around it.
    func select(_ index: Int) { pv_collection_select(handle, index) }

    /// The same, in place of another collection. What only that one was
    /// fetching stops.
    func replace(_ before: Collection?, at index: Int) { pv_collection_replace(handle, before?.handle, index) }

    /// Which source of a mix an item is from. Nil if it isn't a mix.
    func source(of index: Int) -> Source? {
        let source = pv_collection_source_of(handle, index)
        return sources.count > 1 && index < count && source < sources.count ? sources[source] : nil
    }

    /// Where an item of a collection loaded earlier is in this one.
    func index(of index: Int, in before: Collection) -> Int? {
        let index = pv_collection_find_same(handle, before.handle, index)
        return index < 0 ? nil : index
    }
}
