import Observation

/// Runs `apply` now and again after anything it read has changed, for as long
/// as `owner` lives. How AppKit views follow the viewer.
@MainActor
func autoupdate<Owner: AnyObject & Sendable>(_ owner: Owner, _ apply: @escaping @MainActor (Owner) -> Void) {
    withObservationTracking {
        apply(owner)
    } onChange: { [weak owner] in
        // The change is only about to happen here.
        Task { @MainActor in
            if let owner { autoupdate(owner, apply) }
        }
    }
}
