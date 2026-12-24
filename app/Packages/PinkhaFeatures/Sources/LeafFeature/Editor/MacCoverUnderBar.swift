import SwiftUI
import UIKit

/// On the Mac the navigation bar paints its own background, and a leaf's
/// cover stops dead under it. Hiding that background lets the cover run
/// beneath the bar's buttons, as it does under the iPhone's glass bar.
/// A leaf without a cover keeps the bar as it is.
///
/// Mac only, and the idiom never changes while the app runs: the branch is
/// taken once.
struct MacCoverUnderBar: ViewModifier {
    let hasCover: Bool

    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            content
                .toolbarBackgroundVisibility(hasCover ? .hidden : .automatic, for: .navigationBar)
                // The Mac's top scroll edge is hard: a dark band with a line
                // under the bar, over the cover. A covered leaf goes without.
                .scrollEdgeEffectHidden(hasCover, for: .top)
        } else {
            content
        }
    }
}
