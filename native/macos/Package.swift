// swift-tools-version: 6.2
import PackageDescription

// Build with build.sh, which builds the core first and passes the flags that
// link it.
let package = Package(
    name: "Pixvitta",
    platforms: [.macOS("27.0")],
    products: [.library(name: "PixvittaUI", targets: ["PixvittaUI"])],
    dependencies: [.package(url: "https://github.com/sparkle-project/Sparkle", exact: "2.11.0")],
    targets: [
        .systemLibrary(name: "CPixvitta"),
        // OpenGL is deprecated, and is still what libmpv draws with.
        .target(name: "PixvittaUI", dependencies: ["CPixvitta", .product(name: "Sparkle", package: "Sparkle")],
                swiftSettings: [.unsafeFlags(["-Xcc", "-DGL_SILENCE_DEPRECATION"])]),
        .executableTarget(name: "Pixvitta", dependencies: ["PixvittaUI"]),
    ]
)
