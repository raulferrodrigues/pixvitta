import CPixvitta
import SwiftUI

/// What is being saved from the web, oldest first, as it was when asked for.
/// A download that ended goes after a moment.
struct Downloads {
    enum State: Int32 { case queued = 1, active, complete, failed }

    struct Entry: Identifiable {
        let id: UInt64
        let item: MediaItem
        let state: State
    }

    private(set) var entries: [Entry] = []
    /// A whole collection is being saved.
    private(set) var wholeCollection = false

    init() {}

    init(of library: OpaquePointer) {
        wholeCollection = pv_library_downloading_all(library)
        guard let handle = pv_library_downloads(library), let items = pv_downloads_items(handle) else { return }
        // The items' collection belongs to the downloads, so it keeps them.
        let collection = Collection(items, of: Owner(handle))
        entries = (0..<collection.count).compactMap { index in
            guard let item = collection.item(at: index), let state = State(rawValue: pv_downloads_state(handle, index))
            else { return nil }
            return Entry(id: pv_downloads_id(handle, index), item: item, state: state)
        }
    }

    /// How the newest download of an item is doing. Nil if there is none.
    func state(of item: MediaItem?) -> State? { entries.last { $0.item == item }?.state }

    private final class Owner {
        let handle: OpaquePointer
        init(_ handle: OpaquePointer) { self.handle = handle }
        deinit { pv_downloads_release(handle) }
    }
}

extension Downloads.State {
    /// For the places that show a mark once a download has started.
    var started: Bool { self != .queued }

    var title: String {
        switch self {
        case .queued: "Waiting to download"
        case .active: "Downloading"
        case .complete: "Downloaded"
        case .failed: "Download failed"
        }
    }
}

/// How a download is doing. Nothing while it waits for its turn.
struct DownloadBadge: View {
    let state: Downloads.State?
    var size = 18.0

    var body: some View {
        Group {
            switch state {
            case nil, .queued: Color.clear
            case .active: ProgressView().controlSize(.small).scaleEffect(size / 18)
            case .complete: symbol("checkmark.circle.fill", .green)
            case .failed: symbol("exclamationmark.circle.fill", .red)
            }
        }
        .frame(width: size, height: size)
        .accessibilityLabel(state?.title ?? "")
    }

    private func symbol(_ name: String, _ color: Color) -> some View {
        Image(systemName: name).font(.system(size: size)).symbolRenderingMode(.palette).foregroundStyle(.white, color)
    }
}

/// The same for the current item, over its picture.
struct CurrentDownload: View {
    let viewer: Viewer
    /// Stays while the badge fades away.
    private let last = State<Downloads.State?>(initialValue: nil)

    init(viewer: Viewer) { self.viewer = viewer }

    var body: some View {
        let state = viewer.downloads.state(of: viewer.current)
        DownloadBadge(state: state ?? last.wrappedValue, size: 24)
            .padding(6)
            .glassEffect(.overMedia, in: .circle)
            .onChange(of: state, initial: true) { _, state in
                if let state { last.wrappedValue = state }
            }
    }
}

/// What the toolbar's downloads button opens.
struct DownloadsList: View {
    let viewer: Viewer

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(viewer.downloads.entries) { entry in
                    HStack(spacing: 10) {
                        DownloadThumbnail(item: entry.item, thumbnailer: viewer.thumbnailer)
                            .frame(width: 36, height: 36)
                            .clipShape(.rect(cornerRadius: 6))
                            .accessibilityHidden(true)
                        Text(entry.item.name).lineLimit(1).truncationMode(.middle).help(entry.item.name)
                        Spacer(minLength: 0)
                        DownloadBadge(state: entry.state)
                    }
                    .padding(.horizontal, 14)
                    .frame(height: 50)
                }
            }
            .padding(.vertical, 6)
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(width: 300, height: min(362, Double(viewer.downloads.entries.count) * 50 + 12))
    }
}

/// An item's thumbnail, once there is one.
private struct DownloadThumbnail: NSViewRepresentable {
    let item: MediaItem
    let thumbnailer: Thumbnailer

    func makeNSView(context: Context) -> ThumbnailView { ThumbnailView() }
    func updateNSView(_ view: ThumbnailView, context: Context) { 
        view.show(item, isVideo: item.collection.isListedVideo(at: item.index), from: thumbnailer)
    }
}
