import SwiftUI
import UIKit
import PinkhaCore

/// Fades the tab bar and the create bubble around a leaf for reader mode, and
/// brings them back. (The navigation bar keeps one item, `readerToolbar`.)
/// It also takes the navigation bar out of sight while its lock stands on the
/// page (`BarGatherer.isLockOnPage`), for the same reasons and in one step: the
/// lock is in the same place on both.
///
/// SwiftUI can only take a bar away (`.toolbar(.hidden)`): it leaves the
/// layout at once, without animating, the safe area changes and the text with
/// it, and the scroll edge effect — drawn where a bar overlaps the list —
/// disappears. Here the bar keeps its place and only stops being seen, so
/// nothing in the leaf is laid out again. The blur it no longer calls for is
/// kept by `SteadyScrollEdges`. No safe area moves, so this cannot feed the loop
/// described in `LeafNavBarMinimizationModifier` either.
///
/// The bars follow `controlsShare` at every frame, by their own alpha: glass is
/// not drawn at all while the alpha of its view is 0, whatever a layer
/// animation shows, and it stays glass in between.
struct ReaderChromeFade: View, @MainActor Animatable {
    let isHidden: Bool
    let hidesNavigationBar: Bool
    /// 0 in full text, 1 with the controls, and all there is between.
    private var controlsShare: CGFloat

    init(isHidden: Bool, hidesNavigationBar: Bool) {
        self.isHidden = isHidden
        self.hidesNavigationBar = hidesNavigationBar
        controlsShare = isHidden ? 0 : 1
    }

    var animatableData: CGFloat {
        get { controlsShare }
        set { controlsShare = newValue }
    }

    var body: some View {
        BarsFader(isHidden: isHidden, hidesNavigationBar: hidesNavigationBar, controlsShare: controlsShare)
    }
}

private struct BarsFader: UIViewControllerRepresentable {
    let isHidden: Bool
    let hidesNavigationBar: Bool
    let controlsShare: CGFloat

    func makeUIViewController(context: Context) -> Fader {
        Fader(isHidden: isHidden, hidesNavigationBar: hidesNavigationBar, controlsShare: controlsShare)
    }

    func updateUIViewController(_ fader: Fader, context: Context) {
        fader.set(isHidden: isHidden, hidesNavigationBar: hidesNavigationBar, controlsShare: controlsShare)
    }

    final class Fader: UIViewController {
        /// Longer than the gap between two pages of a book: `LeafPager`
        /// unmounts a leaf, then mounts the next one a run-loop turn later.
        private static let pageSwapGrace: Duration = .milliseconds(120)

        /// The leaf that last came on screen in each tab controller. It alone
        /// speaks for the bar: a leaf that has left does not bring back what
        /// the next one hides.
        private static let speakers = NSMapTable<UITabBarController, Fader>.weakToWeakObjects()

        private var isHidden: Bool
        private var hidesNavigationBar: Bool
        private var controlsShare: CGFloat
        private let firstTouch = FirstTouch()
        private var isOnScreen = false
        /// Kept for the way out, when the leaf may already be detached.
        private weak var tabs: UITabBarController?
        private weak var navigationBar: UINavigationBar?

        init(isHidden: Bool, hidesNavigationBar: Bool, controlsShare: CGFloat) {
            self.isHidden = isHidden
            self.hidesNavigationBar = hidesNavigationBar
            self.controlsShare = controlsShare
            super.init(nibName: nil, bundle: nil)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        func set(isHidden: Bool, hidesNavigationBar: Bool, controlsShare: CGFloat) {
            guard (isHidden, hidesNavigationBar, controlsShare)
                    != (self.isHidden, self.hidesNavigationBar, self.controlsShare) else { return }
            self.isHidden = isHidden
            self.hidesNavigationBar = hidesNavigationBar
            self.controlsShare = controlsShare
            if isOnScreen { settleBars() }
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            isOnScreen = true
            tabs = tabBarController
            navigationBar = navigationController?.navigationBar
            if let tabs { Self.speakers.setObject(self, forKey: tabs) }
            settleBarsAlongsideTransition()
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            isOnScreen = false
            guard transitionCoordinator == nil else { return settleBarsAlongsideTransition() }
            Task { @MainActor in
                try? await Task.sleep(for: Self.pageSwapGrace)
                UIView.animate(ReaderMode.motion) { self.settleBars() }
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
            let speaker = Self.speakers.object(forKey: tabs).flatMap { $0.isOnScreen ? $0 : nil }
            let hides = speaker?.isHidden ?? false
            navigationBar?.alpha = speaker?.hidesNavigationBar == true ? 0 : 1
            let share = ReaderChromeMotion.barsShare(at: speaker?.controlsShare ?? 1)
            let distance = UIAccessibility.isReduceMotionEnabled ? 0 : ReaderChromeMotion.rise * (1 - share)
            firstTouch.removeFromSuperview()
            // The bar and the create bubble share one container, beside the
            // selected screen; on iPad it holds the floating bar at the top,
            // which `tabBar` does not name.
            for container in tabs.view.subviews where !screen.isDescendant(of: container) {
                for part in container.subviews {
                    part.alpha = share
                    // Towards the edge it stands at: the top for the bar of
                    // an iPad. The sublayers, not the part: a bar that moves
                    // is a safe area that moves.
                    let away: CGFloat = part.frame.midY < container.bounds.midY ? -1 : 1
                    part.layer.sublayerTransform = CATransform3DMakeTranslation(0, away * distance, 0)
                }
                container.isUserInteractionEnabled = !hides
                container.accessibilityElementsHidden = hides
                if !hides, share < FirstTouch.touchable { firstTouch.lie(over: container) }
            }
        }
    }

    /// UIKit gives no touch to a view whose alpha is under 0.01, and the bars
    /// are for the first frames of their return. This lies over the window
    /// then, takes nothing, and makes them touchable just before UIKit looks
    /// for who takes the touch: whoever is that quick does not miss their tab.
    private final class FirstTouch: UIView {
        static let touchable: CGFloat = 0.02
        private weak var container: UIView?

        func lie(over container: UIView) {
            guard let window = container.window else { return }
            self.container = container
            frame = window.bounds
            window.addSubview(self)
        }

        override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
            container?.subviews.forEach { $0.alpha = max($0.alpha, Self.touchable) }
            return nil
        }
    }
}
