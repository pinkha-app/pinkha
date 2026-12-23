import SwiftUI
import UIKit
import PinkhaCore

/// Fades the system bars around a leaf for reader mode, and brings them back.
///
/// SwiftUI can only take a bar away (`.toolbar(.hidden)`): it leaves the
/// layout at once, without animating, the safe area changes and the text with
/// it, and the scroll edge effect — drawn where a bar overlaps the list —
/// disappears. Here the bars keep their place and only stop being seen, so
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

        /// The leaf that last came on screen in each navigation and tab
        /// controller. It alone speaks for their bars: a leaf that has left
        /// does not bring back what the next one hides.
        private static let speakers = NSMapTable<UIViewController, Fader>.weakToWeakObjects()

        var isHidden: Bool {
            didSet { if isOnScreen { settleBars() } }
        }
        private var isOnScreen = false
        /// Kept for the way out, when the leaf may already be detached.
        private var containers: [WeakContainer] = []

        private struct WeakContainer { weak var controller: UIViewController? }

        init(isHidden: Bool) {
            self.isHidden = isHidden
            super.init(nibName: nil, bundle: nil)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            isOnScreen = true
            containers = [navigationController, tabBarController].map(WeakContainer.init)
            for case let controller? in containers.map(\.controller) {
                Self.speakers.setObject(self, forKey: controller)
            }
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
            for case let controller? in containers.map(\.controller) {
                let speaker = Self.speakers.object(forKey: controller)
                let hides = speaker.map { $0.isOnScreen && $0.isHidden } ?? false
                let drifts = hides && !UIAccessibility.isReduceMotionEnabled
                for bar in Self.bars(of: controller) {
                    // The sublayers, not the bar: a bar that moves is a safe
                    // area that moves.
                    bar.view.layer.sublayerTransform = drifts
                        ? CATransform3DMakeTranslation(0, bar.away * Self.drift, 0)
                        : CATransform3DIdentity
                    // Its contents, not the bar: UIKit sets a navigation
                    // bar's own alpha back to 1 when the status bar hides.
                    for part in bar.view.subviews { part.alpha = hides ? Self.unseen : 1 }
                    bar.view.isUserInteractionEnabled = !hides
                    bar.view.accessibilityElementsHidden = hides
                }
            }
        }

        /// What `controller` draws around its content, and which way it eases
        /// off. A tab controller's bar and its accessory share one container,
        /// beside the selected screen; on iPad that container holds the
        /// floating bar at the top, which `tabBar` does not name.
        private static func bars(of controller: UIViewController) -> [(view: UIView, away: CGFloat)] {
            if let navigation = controller as? UINavigationController {
                return [(navigation.navigationBar, -1)]
            }
            guard let tabs = controller as? UITabBarController, let screen = tabs.selectedViewController?.view
            else { return [] }
            let away: CGFloat = tabs.traitCollection.userInterfaceIdiom == .pad ? -1 : 1
            return tabs.view.subviews.filter { !screen.isDescendant(of: $0) }.map { ($0, away) }
        }
    }
}
