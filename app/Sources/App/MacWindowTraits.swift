import PinkhaCore
import UIKit

/// What every Mac window is asked for, sheets included.
///
/// A Mac sheet is not a view of the app's window: it lives in a window of a
/// private scene (`_UIBridgedPresentationWindow`, measured on macOS 27),
/// which `connectedScenes` does not list. Traits set on the app's scene never
/// reach it, so each window is taken as it becomes visible.
///
/// - High contrast: secondary text — dates, placeholders, « New block » — is
///   drawn in a grey that the Mac's dark mode leaves barely readable for low
///   vision. Mac only: iPhone and iPad follow « Increase Contrast » in their
///   own Settings, which this would override.
/// - Parchment: the app's paper (#812).
@MainActor
enum MacWindowTraits {
    private static let windows = NSHashTable<UIWindow>.weakObjects()
    private static var observer: (any NSObjectProtocol)?
    private static var isParchment = false

    static func follow(parchment: Bool) {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return }
        isParchment = parchment
        if observer == nil {
            observer = NotificationCenter.default.addObserver(
                forName: UIWindow.didBecomeVisibleNotification, object: nil, queue: .main
            ) { notification in
                MainActor.assumeIsolated {
                    guard let window = notification.object as? UIWindow else { return }
                    take(window)
                }
            }
        }
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        scenes.flatMap(\.windows).forEach(take)
        windows.allObjects.forEach(take)
    }

    private static func take(_ window: UIWindow) {
        windows.add(window)
        window.traitOverrides.accessibilityContrast = .high
        window.traitOverrides[ParchmentTrait.self] = isParchment
    }
}
