import SwiftUI

extension Viewer {
    /// How many times its normal size the interface is. The media, and what the
    /// system draws, such as the toolbar and the menus, stay as they are.
    var interfaceScale: Double { pow(1.2, Double(settings.interface_zoom) / 2) }

    /// The same for the windows of their own, which stay on the screen. Each
    /// takes less than this at its normal size, or scrolls.
    var windowScale: Double {
        let screen = NSScreen.main?.visibleFrame.size ?? CGSize(width: 1280, height: 800)
        return min(interfaceScale, screen.width / 660, screen.height / 620)
    }
}

extension View {
    /// Makes the view follow the size chosen for the interface. It lays itself
    /// out as if it had that much less room, or more.
    func followingInterfaceZoom(of viewer: Viewer) -> some View {
        modifier(InterfaceZoom { viewer.interfaceScale })
    }

    /// The same for what a window of its own shows.
    func followingInterfaceZoom(ofWindowFor viewer: Viewer) -> some View {
        modifier(InterfaceZoom { viewer.windowScale })
    }

    /// The same for a view that fills its place, and isn't made larger than fits
    /// there. It needs `least` at its normal size.
    func followingInterfaceZoom(of viewer: Viewer, needing least: CGSize) -> some View {
        GeometryReader { area in
            let most = max(1, min(area.size.width / least.width, area.size.height / least.height))
            modifier(InterfaceZoom { min(viewer.interfaceScale, most) })
        }
    }
}

private struct InterfaceZoom: ViewModifier {
    /// Read while the view is made, so that it follows what it reads.
    let size: @MainActor () -> Double
    @Environment(\.displayScale) private var displayScale

    func body(content: Content) -> some View {
        let scale = size()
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
