import SwiftUI
import UIKit
import PinkhaCore

/// Fades the tab bar and the create bubble around a leaf for reader mode, and
/// brings them back. (The navigation bar keeps one item, `readerToolbar`.)
///
/// SwiftUI can only take a bar away (`.toolbar(.hidden)`): it leaves the
/// layout at once, without animating, the safe area changes and the text with
/// it, and the scroll edge effect — drawn where a bar overlaps the list —
/// disappears. Here the bar keeps its place and only stops being seen, so
/// nothing in the leaf is laid out again and the text still dissolves at both
/// ends of the screen. No safe area moves, so this cannot feed the loop
/// described in `LeafNavBarMinimizationModifier` either.
///
/// The timing is the one of the transaction that changed `isHidden`, which
/// `ReaderMode` sets.
struct ReaderChromeFade: UIViewControllerRepresentable {
    let isHidden: Bool

    func makeUIViewController(context: Context) -> Fader { Fader(isHidden: isHidden) }

    func updateUIViewController(_ fader: Fader, context: Context) {
        guard fader.isHidden != isHidden else { return }
        context.animate { fader.isHidden = isHidden }
    }

    final class Fader: UIViewController {
        /// One step above 0.01, where UIKit counts a view as gone and the
        /// list loses its blur at that end of the screen (measured on iOS
        /// 27.3). Nobody can see it either way, but touch and VoiceOver still
        /// could: `settleBars` says no to them.
        private static let unseen: CGFloat = 0.011
        /// How far the bars ease away while they fade.
        private static let drift: CGFloat = 10
        /// Longer than the gap between two pages of a book: `LeafPager`
        /// unmounts a leaf, then mounts the next one a run-loop turn later.
        private static let pageSwapGrace: Duration = .milliseconds(120)

        /// The leaf that last came on screen in each tab controller. It alone
        /// speaks for the bar: a leaf that has left does not bring back what
        /// the next one hides.
        private static let speakers = NSMapTable<UITabBarController, Fader>.weakToWeakObjects()

        var isHidden: Bool {
            didSet { if isOnScreen { settleBars() } }
        }
        private var isOnScreen = false
        /// Kept for the way out, when the leaf may already be detached.
        private weak var tabs: UITabBarController?

        init(isHidden: Bool) {
            self.isHidden = isHidden
            super.init(nibName: nil, bundle: nil)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            isOnScreen = true
            tabs = tabBarController
            if let tabs { Self.speakers.setObject(self, forKey: tabs) }
            settleBarsAlongsideTransition()
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            isOnScreen = false
            guard transitionCoordinator == nil else { return settleBarsAlongsideTransition() }
            Task { @MainActor in
                try? await Task.sleep(for: Self.pageSwapGrace)
                UIView.animate(ReaderMode.leaving) { self.settleBars() }
            }
        }

        /// The bars go and come with the leaf during a push or a pop, a
        /// swipe back held under the finger included. Said again at the end:
        /// a swipe that is abandoned puts the first leaf back on screen.
        private func settleBarsAlongsideTransition() {
            guard let coordinator = transitionCoordinator else { return settleBars() }
            coordinator.animate { _ in self.settleBars() } completion: { _ in self.settleBars() }
        }

        private func settleBars() {
            guard let tabs, let screen = tabs.selectedViewController?.view else { return }
            let hides = Self.speakers.object(forKey: tabs).map { $0.isOnScreen && $0.isHidden } ?? false
            let drifts = hides && !UIAccessibility.isReduceMotionEnabled
            // Towards the edge it stands at: the top on iPad.
            let away: CGFloat = tabs.traitCollection.userInterfaceIdiom == .pad ? -1 : 1
            // The bar and the create bubble share one container, beside the
            // selected screen; on iPad it holds the floating bar at the top,
            // which `tabBar` does not name.
            for container in tabs.view.subviews where !screen.isDescendant(of: container) {
                // The sublayers, not the container: a bar that moves is a
                // safe area that moves.
                container.layer.sublayerTransform = drifts
                    ? CATransform3DMakeTranslation(0, away * Self.drift, 0)
                    : CATransform3DIdentity
                for part in container.subviews { part.alpha = hides ? Self.unseen : 1 }
                container.isUserInteractionEnabled = !hides
                container.accessibilityElementsHidden = hides
            }
        }
    }
}
