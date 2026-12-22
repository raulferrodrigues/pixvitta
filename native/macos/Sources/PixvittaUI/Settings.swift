import CPixvitta

enum FileOrder: Int32, CaseIterable {
    case name, kind, lastOpened, dateAdded, dateModified, dateCreated, size, random

    var title: String {
        switch self {
        case .name: "Name"
        case .kind: "Kind"
        case .lastOpened: "Date Last Opened"
        case .dateAdded: "Date Added"
        case .dateModified: "Date Modified"
        case .dateCreated: "Date Created"
        case .size: "Size"
        case .random: "Random"
        }
    }
}

enum Layout: Int32, CaseIterable {
    case classic, immersive

    var title: String { self == .classic ? "Classic" : "Immersive" }
}

enum MediaSize: Int32, CaseIterable {
    case nativeOrSmaller, fitWindow

    var title: String { self == .nativeOrSmaller ? "Native or Smaller" : "Fit Window" }
}

/// The core's numbers as the choices they stand for.
extension pv_settings {
    var order: FileOrder {
        get { FileOrder(rawValue: file_order) ?? .name }
        set { file_order = newValue.rawValue }
    }
    var arrangement: Layout {
        get { Layout(rawValue: layout) ?? .classic }
        set { layout = newValue.rawValue }
    }
    var size: MediaSize {
        get { MediaSize(rawValue: media_size) ?? .nativeOrSmaller }
        set { media_size = newValue.rawValue }
    }
    var continuous: Bool {
        get { view_mode == Int32(PV_VIEW_CONTINUOUS.rawValue) }
        set { view_mode = Int32((newValue ? PV_VIEW_CONTINUOUS : PV_VIEW_SINGLE).rawValue) }
    }

    /// Whether both list a folder's files the same way.
    func lists(like other: pv_settings) -> Bool {
        file_order == other.file_order && reverse_file_order == other.reverse_file_order
            && include_hidden == other.include_hidden
    }
}
