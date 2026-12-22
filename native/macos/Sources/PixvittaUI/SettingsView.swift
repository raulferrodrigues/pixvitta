import CPixvitta
import SwiftUI

/// The settings window.
struct SettingsView: View {
    let viewer: Viewer
    let updates: Updates

    var body: some View {
        Form {
            Section("Viewer") {
                picker("Layout", "How controls are arranged around the media.", \.arrangement) { $0.title }
                picker("Media size", "How images and videos fit the window.", \.size) { $0.title }
                toggle("Unobtrusive controls", "Fade the controls until the pointer comes near them.", \.auto_hide_controls)
                toggle("Glow effects", "Add a soft accent glow to highlights and the start screen.", \.glow_effects)
            }
            Section("Playback") {
                toggle("Autoplay videos", "Start playing when a video comes on screen.", \.video_autoplay)
                toggle("Loop videos by default", nil, \.video_loop)
                toggle("Show video controls", "Show them over the video when the pointer moves.", \.video_controls)
            }
            Section {
                picker("Sort files by", nil, \.order) { $0.title }
                toggle("Reverse order", nil, \.reverse_file_order)
                toggle("Wrap at folder ends", "Continue from the last file to the first, and back.", \.wrap_navigation)
                toggle("Include hidden files", nil, \.include_hidden)
            } header: {
                Text("Navigation")
            } footer: {
                Text("Each folder remembers its own layout, media size and order.")
                    .font(.caption).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
            }
            Section("Accounts") {
                LabeledContent {
                    if viewer.signedIn { Button("Sign Out", action: viewer.signOut) } else { SignInButton() }
                } label: {
                    label(viewer.signedIn ? "ExHentai (signed in)" : "ExHentai",
                          "Opens ExHentai galleries with your E-Hentai forums account.")
                }
            }
            Section("Updates") {
                LabeledContent {
                    Button(updates.found == nil ? "Check for Updates…" : "Update…", action: updates.check)
                        .disabled(!updates.canCheck)
                } label: {
                    label(updates.found.map { "Pixvitta \($0) is available" } ?? "\(Build.name) \(Build.version)",
                          Updates.isPossible ? "Looks for updates by itself too." : "This build doesn’t get updates.")
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 500)
        .scrolling(over: tallest)
    }

    /// What fits on the screen under the window's title. The rest scrolls.
    private var tallest: Double {
        ((NSScreen.main?.visibleFrame.height ?? 800) - 40) / viewer.interfaceScale
    }

    private func picker<Value: Hashable & CaseIterable>(
        _ title: String, _ description: String?, _ setting: WritableKeyPath<pv_settings, Value>,
        name: @escaping (Value) -> String
    ) -> some View where Value.AllCases: RandomAccessCollection {
        Picker(selection: binding(setting)) {
            ForEach(Value.allCases, id: \.self) { Text(name($0)) }
        } label: {
            label(title, description)
        }
    }

    private func toggle(_ title: String, _ description: String?,
                        _ setting: WritableKeyPath<pv_settings, Bool>) -> some View {
        Toggle(isOn: binding(setting)) { label(title, description) }
    }

    @ViewBuilder
    private func label(_ title: String, _ description: String?) -> some View {
        Text(title)
        if let description { Text(description) }
    }

    private func binding<Value: Equatable>(_ setting: WritableKeyPath<pv_settings, Value>) -> Binding<Value> {
        Binding { viewer.settings[keyPath: setting] } set: { viewer.change(setting, to: $0) }
    }
}

private extension View {
    /// Gives something that can scroll all the height it needs, up to a limit.
    func scrolling(over limit: Double) -> some View { LimitedHeight(limit: limit) { self } }
}

private struct LimitedHeight: SwiftUI.Layout {
    let limit: Double

    func sizeThatFits(proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)) ?? .zero
        return CGSize(width: size.width, height: min(size.height, limit))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// The window that lists what the keyboard and the trackpad do.
struct ShortcutsView: View {
    private struct Group: Identifiable {
        let title: String
        let rows: [(name: String, keys: String)]
        var id: String { title }
    }

    private static let columns: [[Group]] = [
        [
            Group(title: "Navigation", rows: [("Previous or next file", "←  →, Swipe"), ("Open folder", "⌘O"),
                                              ("Refresh folder", "⌘R"),
                                              ("Download from the web", "⌘S, 0 on the keypad")]),
            Group(title: "Viewing", rows: [
                ("Zoom in or out", "⌘+  ⌘−"), ("Reset zoom", "⌘0"), ("Zoom at the pointer", "Pinch, ⌘ Scroll"),
                ("Pan a zoomed image", "Drag, Scroll"), ("Full screen", "F, ⌃⌘F"),
            ]),
        ],
        [
            Group(title: "Video", rows: [("Play or pause", "Space, K"), ("Back or forward 5 seconds", "J  L")]),
            Group(title: "Continuous Scroll", rows: [
                ("Scroll", "↑  ↓"), ("Scroll a page", "Space, ⇧Space"), ("Start or end", "↖  ↘"),
                ("Column width", "⌘+  ⌘−, Pinch, ⌘ Scroll"),
            ]),
            Group(title: "App", rows: [("Show or hide filmstrip", "⌃⌘S"), ("Show or hide sources", "⌘B"), ("Add folder", "⇧⌘O"),
                                       ("Settings", "⌘,"), ("Interface size", "⇧⌘+  ⇧⌘−"), ("Normal interface size", "⇧⌘0"),
                                       ("Keyboard shortcuts", "?")]),
        ],
    ]

    var body: some View {
        HStack(alignment: .top, spacing: 36) {
            ForEach(Self.columns.indices, id: \.self) { column in
                VStack(alignment: .leading, spacing: 22) {
                    ForEach(Self.columns[column]) { group in
                        VStack(alignment: .leading, spacing: 9) {
                            Text(group.title).font(.headline)
                            ForEach(group.rows, id: \.name) { row in
                                HStack {
                                    Text(row.name)
                                    Spacer(minLength: 16)
                                    Text(row.keys).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                .frame(width: 270)
            }
        }
        .padding(28)
        .fixedSize()
    }
}
