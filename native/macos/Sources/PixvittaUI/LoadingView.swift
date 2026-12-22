import AppKit
import CPixvitta
import CoreImage

/// Covers an item from the web while its file is on its way: a spinner over
/// the item's thumbnail, blurred. An item that is there almost at once doesn't
/// show it.
@MainActor
final class LoadingView: NSView {
    private let thumbnailer: Thumbnailer
    private let backdrop = CALayer()
    private let spinner = NSProgressIndicator()
    private var item: MediaItem?
    private var fetch: Fetch?
    private var timer: Timer?

    private static let delay = 0.12

    init(thumbnailer: Thumbnailer) {
        self.thumbnailer = thumbnailer
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = CGColor(srgbRed: 0x0b / 255, green: 0x0d / 255, blue: 0x10 / 255, alpha: 1)
        clipsToBounds = true
        backdrop.contentsGravity = .resizeAspectFill
        backdrop.opacity = 0.25
        backdrop.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull()]
        layer?.addSublayer(backdrop)
        spinner.style = .spinning
        spinner.controlSize = .regular
        spinner.isDisplayedWhenStopped = false
        spinner.sizeToFit()
        addSubview(spinner)
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    /// Shows an item as loading, or nothing.
    func show(_ item: MediaItem?) {
        guard item != self.item else { return }
        self.item = item
        backdrop.contents = nil
        guard let item else {
            fetch = nil
            timer?.invalidate()
            timer = nil
            spinner.stopAnimation(nil)
            isHidden = true
            return
        }
        fetch = Fetch(item, PV_PART_THUMBNAIL) { [weak self] in self?.read() }
        read()
        guard isHidden, timer == nil else { return }
        timer = .scheduledTimer(withTimeInterval: Self.delay, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.isHidden = false
                self?.spinner.startAnimation(nil)
            }
        }
    }

    private func read() {
        guard let fetch, fetch.ready, let item else { return }
        self.fetch = nil
        Decoders.thumbnails.addOperation { [thumbnailer, weak self] in
            guard let picture = fetch.thumbnail(from: thumbnailer, onlyCached: false),
                  let blurred = Self.blur(picture.image) else { return }
            let result = Blurred(image: blurred)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    if let self, self.item == item { self.backdrop.contents = result.image }
                }
            }
        }
    }

    private struct Blurred: @unchecked Sendable { let image: CGImage }

    /// A thumbnail is small, so a few of its pixels are many on screen.
    private nonisolated static func blur(_ image: CGImage) -> CGImage? {
        let source = CIImage(cgImage: image)
        return CIContext().createCGImage(source.clampedToExtent().applyingGaussianBlur(sigma: 6), from: source.extent)
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        backdrop.frame = bounds
        CATransaction.commit()
        spinner.setFrameOrigin(CGPoint(x: bounds.midX - spinner.frame.width / 2,
                                       y: bounds.midY - spinner.frame.height / 2))
    }
}
