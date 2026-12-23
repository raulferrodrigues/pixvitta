import SwiftUI

/// A field for an address to open, and what can be opened.
struct AddressField: View {
    let viewer: Viewer
    // As in RecentRow: what `@State` stands for.
    private let address = State(initialValue: "")

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                TextField("Address", text: address.projectedValue, prompt: Text("Paste a supported URL"))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .autocorrectionDisabled()
                    .onSubmit(open)
                Button("Open Source", action: open).buttonStyle(.glass).disabled(viewer.loading)
            }
            .controlSize(.large)
            Text("Supports 4chan thread, E-Hentai, ExHentai, and nhentai gallery URLs.")
                .font(.caption).foregroundStyle(.secondary)
        }
    }

    private func open() { viewer.openAddress(address.wrappedValue) }
}

struct SignInButton: View {
    var body: some View {
        Button("Sign In…") { NSApp.sendAction(#selector(Commands.signIn), to: nil, from: nil) }
    }
}

/// Opens an address while a collection is open. It stays until that worked.
struct AddressSheet: View {
    let viewer: Viewer
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Open from the Web").font(.headline)
            AddressField(viewer: viewer)
            if let error = viewer.error {
                HStack {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .symbolRenderingMode(.multicolor)
                        .fixedSize(horizontal: false, vertical: true)
                    if viewer.signInNeeded { Spacer(); SignInButton() }
                }
            }
            HStack {
                if viewer.loading { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel, action: close).keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 520)
        .onChange(of: viewer.collection.map(ObjectIdentifier.init)) { close() }
    }
}
