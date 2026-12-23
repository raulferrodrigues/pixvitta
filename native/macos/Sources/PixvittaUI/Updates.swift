import Observation
import Sparkle

/// Keeps the app up to date, through Sparkle. It looks for updates when the
/// app starts and every four hours, until it finds one. That only shows as a
/// dot until the user asks for it; Sparkle's own windows do the rest.
///
/// Only a package has the key its updates are signed with (package.sh). Any
/// other build never looks for one.
@MainActor @Observable
final class Updates: NSObject {
    /// The version of an update the user hasn't seen to yet.
    private(set) var found: String?
    /// Whether `check` does anything. Not while it is looking already.
    private(set) var canCheck = false

    @ObservationIgnored private var controller: SPUStandardUpdaterController?
    @ObservationIgnored private var watch: NSKeyValueObservation?

    static let isPossible = Bundle.main.object(forInfoDictionaryKey: "SUPublicEDKey") != nil

    /// Call it once the app has started.
    func start() {
        guard Self.isPossible, controller == nil else { return }
        let controller = SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: nil,
                                                      userDriverDelegate: self)
        self.controller = controller
        // Sparkle only changes it on the main thread.
        watch = controller.updater.observe(\.canCheckForUpdates, options: [.initial, .new]) { [weak self] updater, _ in
            MainActor.assumeIsolated { self?.canCheck = updater.canCheckForUpdates }
        }
        if controller.updater.automaticallyChecksForUpdates { controller.updater.checkForUpdatesInBackground() }
    }

    /// Looks for an update and says how it went, or shows the one it found.
    func check() { controller?.checkForUpdates(nil) }
}

extension Updates: @MainActor SPUStandardUserDriverDelegate {
    var supportsGentleScheduledUpdateReminders: Bool { true }

    func standardUserDriverShouldHandleShowingScheduledUpdate(_ update: SUAppcastItem,
                                                              andInImmediateFocus immediateFocus: Bool) -> Bool { false }

    func standardUserDriverWillHandleShowingUpdate(_ handleShowingUpdate: Bool, forUpdate update: SUAppcastItem,
                                                   state: SPUUserUpdateState) {
        found = update.displayVersionString
    }

    func standardUserDriverWillFinishUpdateSession() { found = nil }
}
