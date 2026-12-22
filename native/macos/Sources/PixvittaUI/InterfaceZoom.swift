import SwiftUI

extension Viewer {
    /// How many times its normal size the interface is. The media, and what the
    /// system draws, such as the toolbar and the menus, stay as they are.
    var interfaceScale: Double { pow(1.2, Double(settings.interface_zoom) / 2) }
}

extension View {
    /// Makes the view follow the size chosen for the interface. It lays itself
    /// out as if it had that much less room, or more.
    func followingInterfaceZoom(of viewer: Viewer) -> some View { modifier(InterfaceZoom(viewer: viewer)) }
}

private struct InterfaceZoom: ViewModifier {
    let viewer: Viewer
    @Environment(\.displayScale) private var displayScale

    func body(content: Content) -> some View {
        let scale = viewer.interfaceScale
        ScaledLayout(scale: scale) {
            content
                // Text is drawn with the pixels it has on the screen, to be sharp.
                .environment(\.displayScale, displayScale * scale)
                .scaleEffect(scale, anchor: .topLeading)
        }
    }
}

/// Gives a view that is drawn `scale` times larger the room it then takes.
private struct ScaledLayout: SwiftUI.Layout {
    let scale: Double

    func sizeThatFits(proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(unscaled(proposal)) ?? .zero
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: LayoutSubviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: unscaled(ProposedViewSize(bounds.size)))
    }

    private func unscaled(_ size: ProposedViewSize) -> ProposedViewSize {
        ProposedViewSize(width: size.width.map { $0 / scale }, height: size.height.map { $0 / scale })
    }
}
