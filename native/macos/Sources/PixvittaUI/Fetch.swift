import CPixvitta
import Foundation

/// An item's file, wanted for as long as this lives. One in a folder is there
/// at once; one from the web takes a while.
final class Fetch: @unchecked Sendable {
    /// Keeps the callback for as long as the core may call it.
    private final class Done: Sendable {
        let run: @MainActor @Sendable () -> Void
        init(_ run: @escaping @MainActor @Sendable () -> Void) { self.run = run }
    }

    private let handle: OpaquePointer?
    private let done: Done

    /// `done` runs once the file is no longer `pending`, unless it wasn't to
    /// begin with or the fetch is gone by then.
    @MainActor
    init(_ item: MediaItem, _ part: pv_part, done run: @escaping @MainActor @Sendable () -> Void) {
        done = Done(run)
        handle = pv_fetch_start(item.collection.handle, item.index, Int32(part.rawValue), { @Sendable context in
            // On the core's thread. The fetch doesn't go before this returns.
            let done = Unmanaged<Done>.fromOpaque(context!).takeUnretainedValue()
            DispatchQueue.main.async { [weak done] in
                MainActor.assumeIsolated { done?.run() }
            }
        }, Unmanaged.passUnretained(done).toOpaque())
    }

    deinit { pv_fetch_release(handle) }

    var status: Int32 { handle.map(pv_fetch_status) ?? Int32(PV_ERROR_NOT_FOUND) }
    var pending: Bool { status == PV_PENDING }
    var ready: Bool { status == PV_OK }

    /// The file, once it is `ready`.
    var path: String { pv_fetch_path(handle).map { String(cString: $0) } ?? "" }

    /// The item's file under its own name, to give to other apps, once a fetch
    /// of `PV_PART_COPY` is `ready`.
    var namedPath: String? { pv_fetch_named_path(handle).map { String(cString: $0) } }

    /// A small picture of the item, once a fetch of its thumbnail is `ready`.
    /// With `onlyCached`, nil if there is none yet instead of making it. Slow,
    /// so not for the main thread.
    func thumbnail(from thumbnailer: Thumbnailer, onlyCached: Bool) -> Picture? {
        handle.flatMap { thumbnailer.load($0, onlyCached: onlyCached) }
    }
}
