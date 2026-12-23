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
/// nothing in the leaf is laid out again. The blur it no longer calls for is
/// kept by `SteadyScrollEdges`. No safe area moves, so this cannot feed the loop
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
        private static let revealKey = "pinkha.reveal"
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
            didSet { if isOnScreen { settleBars(keepsBlurForLast: true) } }
        }
        /// Tells a reveal that was overtaken from the one in progress.
        private var reveals = 0
        private let firstTouch = FirstTouch()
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

        /// - Parameter keepsBlurForLast: the bars count for the blur only once
        ///   they are fully back. The system gives them their full blur as
        ///   soon as their alpha passes 0.01, that is at the first frame of a
        ///   fade, while `SteadyScrollEdges` is still easing it up.
        private func settleBars(keepsBlurForLast: Bool = false) {
            guard let tabs, let screen = tabs.selectedViewController?.view else { return }
            let hides = Self.speakers.object(forKey: tabs).map { $0.isOnScreen && $0.isHidden } ?? false
            let drifts = hides && !UIAccessibility.isReduceMotionEnabled
            // Towards the edge it stands at: the top on iPad.
            let away: CGFloat = tabs.traitCollection.userInterfaceIdiom == .pad ? -1 : 1
            reveals += 1
            firstTouch.removeFromSuperview()
            // The bar and the create bubble share one container, beside the
            // selected screen; on iPad it holds the floating bar at the top,
            // which `tabBar` does not name.
            for container in tabs.view.subviews where !screen.isDescendant(of: container) {
                // The sublayers, not the container: a bar that moves is a
                // safe area that moves.
                container.layer.sublayerTransform = drifts
                    ? CATransform3DMakeTranslation(0, away * Self.drift, 0)
                    : CATransform3DIdentity
                for part in container.subviews {
                    if hides {
                        conceal(part)
                    } else if keepsBlurForLast, part.alpha == 0 {
                        reveal(part)
                    } else {
                        part.alpha = 1
                    }
                }
                container.isUserInteractionEnabled = !hides
                container.accessibilityElementsHidden = hides
            }
        }

        private func conceal(_ part: UIView) {
            if part.layer.animation(forKey: Self.revealKey) != nil {
                let seen = part.layer.presentation()?.opacity ?? 1
                part.layer.removeAnimation(forKey: Self.revealKey)
                UIView.performWithoutAnimation { part.alpha = CGFloat(seen) }
            }
            part.alpha = 0
        }

        /// Fades the part in on screen while its alpha stays at 0, then hands
        /// over to the alpha. UIKit gives no touch to a view at 0: whoever is
        /// quicker than the fade gets the bars at once, blur and all.
        private func reveal(_ part: UIView) {
            let current = reveals
            let fade = CABasicAnimation(keyPath: "opacity")
            fade.fromValue = part.layer.presentation()?.opacity ?? 0
            fade.toValue = 1
            fade.duration = ReaderMode.leavingDuration
            fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
            fade.fillMode = .forwards
            fade.isRemovedOnCompletion = false
            CATransaction.begin()
            CATransaction.setCompletionBlock { [weak self, weak part] in
                guard let self, let part, current == self.reveals,
                      part.layer.animation(forKey: Self.revealKey) != nil else { return }
                UIView.performWithoutAnimation { part.alpha = 1 }
                part.layer.removeAnimation(forKey: Self.revealKey)
                self.firstTouch.removeFromSuperview()
            }
            part.layer.add(fade, forKey: Self.revealKey)
            CATransaction.commit()
            guard let window = part.window else { return }
            firstTouch.frame = window.bounds
            firstTouch.revealed.append(part)
            window.addSubview(firstTouch)
        }
    }

    /// Lies over the window while the bars fade in, takes no touch, and gives
    /// them their alpha back just before UIKit looks for who takes the first.
    private final class FirstTouch: UIView {
        var revealed: [UIView] = []

        override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
            UIView.performWithoutAnimation { revealed.forEach { $0.alpha = 1 } }
            return nil
        }

        override func removeFromSuperview() {
            super.removeFromSuperview()
            revealed = []
        }
    }
}
