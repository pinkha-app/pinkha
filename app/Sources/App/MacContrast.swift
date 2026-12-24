import UIKit

/// Secondary text — dates, placeholders, « New block » — is drawn in grey
/// that the Mac's dark mode leaves barely readable for low vision. Asking
/// the window scene for high contrast makes every system colour (labels,
/// separators, SwiftUI's `.secondary`) take its accessible variant, in the
/// window and in the sheets it presents, without touching a single view.
///
/// Mac only: iPhone and iPad follow « Increase Contrast » in their own
/// Settings, which this would override.
enum MacContrast {
    @MainActor
    static func raise() {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return }
        for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
            scene.traitOverrides.accessibilityContrast = .high
        }
    }
}
