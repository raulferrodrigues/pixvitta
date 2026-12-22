import CPixvitta
import CoreGraphics
import Foundation

/// Decoded pixels in the form Core Animation shows without converting them.
struct Picture: @unchecked Sendable {
    let image: CGImage
    /// The size of the file's own picture, which a thumbnail is smaller than.
    let size: CGSize

    var bytes: Int { image.bytesPerRow * image.height }

    /// The largest texture a Mac's GPU takes, on a side.
    private static let largestSide = 16384.0

    /// Copies the core's pixels and releases them. Slow for a large picture,
    /// so not for the main thread.
    init?(taking source: UnsafeMutablePointer<pv_image>, size: CGSize? = nil) {
        defer { pv_image_release(source) }
        let pixels = source.pointee
        let (width, height) = (Int(pixels.width), Int(pixels.height))
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let data = CFDataCreateWithBytesNoCopy(nil, pixels.pixels, Int(pixels.stride) * height, kCFAllocatorNull),
              let provider = CGDataProvider(data: data),
              let straight = CGImage(
                width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: Int(pixels.stride),
                space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue), provider: provider,
                decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        let scale = min(1, Self.largestSide / Double(max(width, height)))
        let drawn = CGSize(width: max(1, (Double(width) * scale).rounded()),
                           height: max(1, (Double(height) * scale).rounded()))
        guard let context = CGContext(
            data: nil, width: Int(drawn.width), height: Int(drawn.height), bitsPerComponent: 8, bytesPerRow: 0,
            space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        context.setBlendMode(.copy)
        context.interpolationQuality = scale < 1 ? .high : .none
        context.draw(straight, in: CGRect(origin: .zero, size: drawn))
        guard let image = context.makeImage() else { return nil }
        self.image = image
        self.size = size ?? CGSize(width: width, height: height)
    }

    /// Decodes an image file, or the first frame of an animated one.
    static func still(of file: MediaItem) async -> Picture? {
        await Task.detached(priority: .userInitiated) {
            var image: UnsafeMutablePointer<pv_image>?
            guard pv_image_decode(file.path, &image) == PV_OK, let image else { return nil }
            return Picture(taking: image)
        }.value
    }
}

/// Makes and keeps the small pictures of files. Use it from any thread.
final class Thumbnailer: @unchecked Sendable {
    private let handle: OpaquePointer

    init(directory: URL) { handle = pv_thumbnailer_create(directory.path(percentEncoded: false)) }
    deinit { pv_thumbnailer_release(handle) }

    /// With `onlyCached`, nil if there is none yet instead of making it.
    func load(_ file: MediaItem, onlyCached: Bool) -> Picture? {
        var thumbnail = pv_thumbnail()
        guard pv_thumbnailer_load(handle, file.path, onlyCached, &thumbnail) == PV_OK, let image = thumbnail.image
        else { return nil }
        return Picture(taking: image, size: CGSize(width: Double(thumbnail.source_width),
                                                   height: Double(thumbnail.source_height)))
    }
}

/// The threads pictures are decoded on.
enum Decoders {
    /// For the file being looked at, one just left, and one that comes next.
    static let pictures = queue(threads: 3, .userInitiated)
    /// For the many small pictures of a list, so they never keep the file
    /// being looked at waiting.
    static let thumbnails = queue(threads: 4, .utility)

    private static func queue(threads: Int, _ quality: QualityOfService) -> OperationQueue {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = threads
        queue.qualityOfService = quality
        return queue
    }
}
