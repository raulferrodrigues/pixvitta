import SwiftUI

/// The sources the open collection is made of, in the order their items take
/// turns, and ways to add another: an address, a folder, or a recent source.
/// Recent mixes are here too, but open in place of the collection.
struct SourcesPanel: View {
    let viewer: Viewer

    private var sources: [Source] { viewer.collection?.sources ?? [] }
    private var others: [Recent] { viewer.recents.filter { !viewer.isOpen($0) } }
    /// The open mix as the recent ones have it. Nil while it isn't saved.
    private var mix: Recent? { viewer.recents.first { $0.isMix && viewer.isOpen($0) } }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                AddSourceField(viewer: viewer)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        heading("In the Mix")
                        if let mix { CurrentMix(viewer: viewer, mix: mix) }
                    }
                    ForEach(Array(sources.enumerated()), id: \.element.location) { index, source in
                        SourceRow(viewer: viewer, source: source, number: sources.count > 1 ? index + 1 : nil) {
                            viewer.removeSource(at: index)
                        }
                    }
                }
                if !others.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        heading("Recent")
                        ForEach(others, id: \.key) { RecentSourceRow(viewer: viewer, recent: $0) }
                    }
                }
            }
            .padding(14)
        }
        .scrollBounceBehavior(.basedOnSize)
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
    }
}

/// Adds a source by its address or path, or a folder that is picked. What went
/// wrong with that shows below.
private struct AddSourceField: View {
    let viewer: Viewer
    // As in RecentRow: what `@State` stands for.
    private let location = State(initialValue: "")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                TextField("Add a source", text: location.projectedValue, prompt: Text("Paste a URL or path"))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .autocorrectionDisabled()
                    .onSubmit(add)
                    .help("Supports folder paths, and 4chan thread, E-Hentai, ExHentai, and nhentai gallery URLs.")
                Button {
                    NSApp.sendAction(#selector(Commands.addFolder), to: nil, from: nil)
                } label: {
                    Image(systemName: "folder.badge.plus")
                }
                .help("Add a Folder…")
                .accessibilityLabel("Add a Folder…")
                .disabled(viewer.loading)
            }
            if viewer.loading { ProgressView().controlSize(.small) }
            if let error = viewer.error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .symbolRenderingMode(.multicolor)
                    .font(.caption)
                    .fixedSize(horizontal: false, vertical: true)
                if viewer.signInNeeded { SignInButton().controlSize(.small) }
            } else if let notice = viewer.notice {
                Label(notice, systemImage: "info.circle").font(.caption).foregroundStyle(.secondary)
            }
        }
    }

    /// What was entered stays if it can't be added, to be corrected.
    private func add() {
        let entered = location.wrappedValue
        guard !viewer.loading else { return }
        viewer.add(entered.trimmingCharacters(in: .whitespacesAndNewlines)) {
            if location.wrappedValue == entered { location.wrappedValue = "" }
        }
    }
}

/// The open mix's name, once it is pinned, and its pin.
private struct CurrentMix: View {
    let viewer: Viewer
    let mix: Recent

    var body: some View {
        if viewer.renamingMix == mix.mix {
            MixNameField(viewer: viewer, mix: mix)
        } else if mix.pinned {
            Button { viewer.renamingMix = mix.mix } label: {
                Text(mix.title).font(.subheadline.weight(.semibold)).lineLimit(1).truncationMode(.tail)
            }
            .buttonStyle(.plain)
            .help("Rename")
            .accessibilityLabel("Rename \(mix.title)")
        }
        Spacer(minLength: 0)
        PinButton(viewer: viewer, mix: mix)
    }
}

struct PinButton: View {
    let viewer: Viewer
    let mix: Recent

    var body: some View {
        Button { viewer.pin(mix, !mix.pinned) } label: {
            Image(systemName: mix.pinned ? "pin.fill" : "pin")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(mix.pinned ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                .frame(width: 24, height: 24)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(mix.pinned ? "Unpin" : "Pin")
        .accessibilityLabel(mix.pinned ? "Unpin \(mix.title)" : "Pin \(mix.title)")
    }
}

/// Names a pinned mix, in place of its title. Return or leaving it saves the
/// name, and Escape doesn't.
struct MixNameField: View {
    let viewer: Viewer
    let mix: Recent
    private let name: State<String>
    private let focused = FocusState<Bool>()

    init(viewer: Viewer, mix: Recent) {
        self.viewer = viewer
        self.mix = mix
        name = State(initialValue: mix.title)
    }

    var body: some View {
        TextField("Name of the mix", text: name.projectedValue)
            .textFieldStyle(.roundedBorder)
            .labelsHidden()
            .controlSize(.small)
            .focused(focused.projectedValue)
            .onAppear { focused.wrappedValue = true }
            .onSubmit { finish(saving: true) }
            .onExitCommand { finish(saving: false) }
            .onChange(of: focused.wrappedValue) { _, now in if !now { finish(saving: true) } }
    }

    private func finish(saving: Bool) {
        // Leaving it comes after Return and Escape too.
        guard viewer.renamingMix == mix.mix else { return }
        viewer.renamingMix = nil
        if saving { viewer.rename(mix, to: name.wrappedValue) }
    }
}

/// What the menu of a recent mix has in it.
struct MixMenu: View {
    let viewer: Viewer
    let mix: Recent

    var body: some View {
        Button(mix.pinned ? "Unpin" : "Pin") { viewer.pin(mix, !mix.pinned) }
        Button("Rename…") { viewer.renamingMix = mix.mix }.disabled(!mix.pinned)
        Divider()
        Button("Remove from Recent") { viewer.forgetRecent(mix) }
    }
}

private struct SourceRow: View {
    let viewer: Viewer
    let source: Source
    /// Its place in the order. Nil for the only one, which can't go either.
    let number: Int?
    let remove: () -> Void

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            if let number {
                Text("\(number)").font(.caption.weight(.semibold).monospacedDigit()).foregroundStyle(.tint)
            }
            Image(systemName: source.isFromWeb ? "globe" : "folder").foregroundStyle(.secondary).frame(width: 18)
            VStack(alignment: .leading, spacing: 1) {
                Text(source.title).fontWeight(.medium).lineLimit(1).help(source.title)
                if let problem = viewer.problem(of: source) {
                    // In full, as it is the only place that says so.
                    Text(problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
                    if source.needsSignIn {
                        SignInButton().controlSize(.small).disabled(viewer.loading)
                            .accessibilityLabel("Sign in to open \(source.title)")
                    }
                } else {
                    Text(source.origin ?? (source.count == 1 ? "1 item" : "\(source.count) items"))
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
            if number != nil {
                Button(action: remove) {
                    Image(systemName: "xmark").font(.system(size: 10, weight: .semibold)).frame(width: 24, height: 24)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .disabled(viewer.loading)
                .help("Remove from the Mix")
                .accessibilityLabel("Remove \(source.title)")
            }
        }
        .padding(.vertical, 5)
    }
}

/// The whole row adds the source, or opens the mix.
private struct RecentSourceRow: View {
    let viewer: Viewer
    let recent: Recent
    private let hover = State(initialValue: false)

    private var hovered: Bool { hover.wrappedValue }

    var body: some View {
        HStack(spacing: 8) {
            // In place of the icon, far from what the rest of the row does.
            Button { viewer.forgetRecent(recent) } label: {
                Image(systemName: hovered ? "xmark" : recent.symbol).foregroundStyle(.secondary)
                    .frame(width: 24, height: 24).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help("Remove from Recent")
            .accessibilityLabel("Remove \(recent.title) from Recent")
            if viewer.renamingMix == recent.mix, recent.isMix {
                MixNameField(viewer: viewer, mix: recent)
            } else {
                Button { if recent.isMix { viewer.open(recent) } else { viewer.add(recent) } } label: {
                    HStack(spacing: 8) {
                        VStack(alignment: .leading, spacing: 1) {
                            HStack(spacing: 4) {
                                Text(recent.title)
                                if recent.pinned { Image(systemName: "pin.fill").font(.system(size: 8)).foregroundStyle(.tint) }
                            }
                            Text(recent.detail).font(.caption).foregroundStyle(.secondary)
                                .truncationMode(recent.isMix ? .tail : .middle)
                        }
                        .lineLimit(1)
                        Spacer(minLength: 0)
                        if recent.isMix {
                            Text("Open").font(.caption.weight(.semibold)).padding(.horizontal, 8).padding(.vertical, 3)
                                .background(.quaternary, in: .capsule)
                        } else {
                            Image(systemName: "plus").font(.system(size: 11, weight: .bold)).foregroundStyle(.tint)
                                .frame(width: 24)
                        }
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(viewer.loading)
                .accessibilityLabel(recent.isMix ? "Open \(recent.title)" : "Add \(recent.title)")
            }
        }
        .padding(.vertical, 4)
        .background(.white.opacity(hovered ? 0.06 : 0), in: .rect(cornerRadius: 8))
        .onHover { hover.wrappedValue = $0 }
        .contextMenu { if recent.isMix { MixMenu(viewer: viewer, mix: recent) } }
    }
}
