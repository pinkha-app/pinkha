import UIKit

/// Extra running time asked of iOS while work started in the background
/// finishes (`beginBackgroundTask(withName:expirationHandler:)`). Ended
/// once: by the work when it is done, or by iOS when the time is up —
/// whichever comes first. An assertion never ended gets the app killed.
@MainActor
final class BackgroundAssertion {
    private var identifier: UIBackgroundTaskIdentifier = .invalid

    init(name: String) {
        identifier = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            // Called on the main thread (its documentation).
            MainActor.assumeIsolated { self?.end() }
        }
    }

    func end() {
        guard identifier != .invalid else { return }
        UIApplication.shared.endBackgroundTask(identifier)
        identifier = .invalid
    }
}
