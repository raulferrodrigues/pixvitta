import SwiftUI

/// What the app opens with when it isn't given anything: ways to open a folder
/// or an address, and what was opened before.
struct StartScreen: View {
    let viewer: Viewer
    let updates: Updates

    var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            HStack(spacing: 16) {
                Image(nsImage: NSApp.applicationIconImage)
                    .resizable()
                    .frame(width: 72, height: 72)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 10) {
                        // The badge says which build it is.
                        Text("Pixvitta").font(.system(size: 30, weight: .bold))
                        if !Build.isStable { DevBadge() }
                        Text("v\(Build.version)").foregroundStyle(.secondary)
                    }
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
                .shadow(color: .accentColor.opacity(viewer.settings.glow_effects ? 0.55 : 0), radius: 12, y: 5)
                Button {
                    NSApp.sendAction(#selector(Commands.showSettings), to: nil, from: nil)
                } label: {
                    Image(systemName: "gear")
                }
                .buttonStyle(.glass)
                .controlSize(.large)
                .overlay(alignment: .topTrailing) {
                    if updates.found != nil { Circle().fill(.red).frame(width: 9, height: 9).accessibilityHidden(true) }
                }
                .help(updates.found == nil ? "Settings" : "Settings (an update is available)")
                .accessibilityLabel(updates.found == nil ? "Settings" : "Settings, an update is available")
            }
            VStack(alignment: .leading, spacing: 8) {
                Text("From the Web").font(.headline).foregroundStyle(.secondary)
                AddressField(viewer: viewer)
            }
            .padding(.horizontal, 12)
            if !viewer.recents.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Recent").font(.headline).foregroundStyle(.secondary).padding(.leading, 12)
                    ScrollView {
                        LazyVStack(spacing: 2) {
                            ForEach(viewer.recents, id: \.key) { RecentRow(viewer: viewer, recent: $0) }
                        }
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(maxHeight: min(320, Double(viewer.recents.count) * 50))
                }
            }
        }
        .frame(maxWidth: 560)
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { if viewer.settings.glow_effects { StartGlow() } }
    }
}

/// A light from above and a fainter one from below, behind the start screen.
private struct StartGlow: View {
    var body: some View {
        ZStack {
            light(.accentColor.opacity(0.14), from: .top)
            light(.purple.opacity(0.08), from: .bottom)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func light(_ color: Color, from edge: UnitPoint) -> some View {
        EllipticalGradient(colors: [color, .clear], center: edge, endRadiusFraction: 0.55)
    }
}

/// Marks a development build.
private struct DevBadge: View {
    var body: some View {
        Text("DEV")
            .font(.system(size: 10, weight: .bold))
            .tracking(1.2)
            .foregroundStyle(.white)
            .padding(.horizontal, 8)
            .frame(height: 20)
            .background(Color(red: 0x7c / 255, green: 0x3a / 255, blue: 0xed / 255), in: .capsule)
            .help("Development build \(Build.version)")
            .accessibilityLabel("Development build \(Build.version)")
    }
}

private struct RecentRow: View {
    let viewer: Viewer
    let recent: Recent
    // Not `@State`: from macOS 27 that is a macro, and only Xcode has what
    // expands it. This is what it stands for.
    private let hover = State(initialValue: false)

    private var hovered: Bool { hover.wrappedValue }

    private var renaming: Bool { recent.isMix && viewer.renamingMix == recent.mix }

    var body: some View {
        HStack(spacing: 0) {
            Button {
                viewer.open(recent)
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: recent.isMix ? "square.stack.3d.up.fill" : recent.isFromWeb ? "globe" : "folder.fill").font(.system(size: 18)).foregroundStyle(.tint).frame(width: 26)
                    VStack(alignment: .leading, spacing: 1) {
                        if renaming { MixNameField(viewer: viewer, mix: recent) } else { Text(recent.title).fontWeight(.medium) }
                        Text(recent.detail)
                            .font(.caption).foregroundStyle(.secondary).truncationMode(recent.isMix ? .tail : .middle)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.leading, 12)
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(renaming)
            if recent.isMix { PinButton(viewer: viewer, mix: recent).opacity(hovered || recent.pinned ? 1 : 0) }
            Button {
                viewer.forgetRecent(recent)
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
        .contextMenu { if recent.isMix { MixMenu(viewer: viewer, mix: recent) } }
    }
}
