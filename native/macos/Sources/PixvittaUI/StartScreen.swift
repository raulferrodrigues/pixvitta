import SwiftUI

/// What the app opens with when it isn't given anything: a button to open a
/// folder, and the ones opened before.
struct StartScreen: View {
    let viewer: Viewer

    var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            HStack(spacing: 16) {
                Image(nsImage: NSApp.applicationIconImage)
                    .resizable()
                    .frame(width: 72, height: 72)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Pixvitta").font(.system(size: 30, weight: .bold))
                    Text("Open a folder, or drop one here.").foregroundStyle(.secondary)
                }
                Spacer()
                Button {
                    NSApp.sendAction(#selector(Commands.openFolder), to: nil, from: nil)
                } label: {
                    Label("Open Folder…", systemImage: "folder").padding(.horizontal, 4)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
            }
            if !viewer.recentFolders.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Recent").font(.headline).foregroundStyle(.secondary).padding(.leading, 12)
                    ScrollView {
                        LazyVStack(spacing: 2) {
                            ForEach(viewer.recentFolders, id: \.self) { RecentFolder(viewer: viewer, path: $0) }
                        }
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(maxHeight: min(320, Double(viewer.recentFolders.count) * 50))
                }
            }
        }
        .frame(maxWidth: 560)
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct RecentFolder: View {
    let viewer: Viewer
    let path: String
    // Not `@State`: from macOS 27 that is a macro, and only Xcode has what
    // expands it. This is what it stands for.
    private let hover = State(initialValue: false)

    private var hovered: Bool { hover.wrappedValue }

    var body: some View {
        HStack(spacing: 0) {
            Button {
                viewer.open(URL(fileURLWithPath: path))
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "folder.fill").font(.system(size: 18)).foregroundStyle(.tint).frame(width: 26)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(FileManager.default.displayName(atPath: path)).fontWeight(.medium)
                        Text((path as NSString).abbreviatingWithTildeInPath)
                            .font(.caption).foregroundStyle(.secondary).truncationMode(.middle)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.leading, 12)
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            Button {
                viewer.forgetRecent(path)
            } label: {
                Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)).frame(width: 32, height: 32)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .opacity(hovered ? 1 : 0)
            .help("Remove from Recent")
            .accessibilityLabel("Remove from Recent")
            .padding(.trailing, 6)
        }
        .frame(height: 48)
        .background(.white.opacity(hovered ? 0.08 : 0), in: .rect(cornerRadius: 12))
        .onHover { hover.wrappedValue = $0 }
    }
}
