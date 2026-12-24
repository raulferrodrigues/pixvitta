import Foundation

/// What this build of the app is, as build.sh wrote it in Info.plist. Anything
/// else that runs this code counts as a development build.
enum Build {
    static let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.0.0"
    static let isStable = Bundle.main.object(forInfoDictionaryKey: "PixvittaFlavor") as? String == "stable"
    static let name = isStable ? "Pixvitta" : "Pixvitta Dev"
    /// Names the folders of the library and the cache. The Electron app has
    /// its own while both exist.
    static let dataName = isStable ? "Pixvitta Native" : "Pixvitta Native Dev"
    /// Names the folder of what comes from the web, the same for every build:
    /// the core lets one app at a time use it, as two would together send a
    /// site more requests than it allows.
    static let webName = "Pixvitta Native"
    /// Names the file an app locks while it uses the web, also the same for
    /// every build. It is not in the cache, which can be cleared meanwhile.
    static let webLockName = "Pixvitta Native Web.lock"
}
