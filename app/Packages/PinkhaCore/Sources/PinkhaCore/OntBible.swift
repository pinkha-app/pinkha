#if canImport(UIKit)
import UIKit
import PinkhaFFI

/// The ONT Bible app, which Pinkha quotes verses from.
@MainActor
public enum OntBible {
    public static let appStorePage = URL(string: "https://apps.apple.com/app/id6801192372")!

    /// Opens a passage, given by its address on the ONT site, in the ONT
    /// Bible app; `otherwise` runs when the app is not on this device.
    public static func open(_ webURL: URL, otherwise: @escaping @MainActor () -> Void) {
        guard let appURL = ontAppUrl(webUrl: webURL.absoluteString).flatMap(URL.init(string:)) else {
            return otherwise()
        }
        UIApplication.shared.open(appURL, options: [:]) { opened in
            if !opened { otherwise() }
        }
    }
}
#endif
