import SwiftUI
import UIKit

/// The way back, wherever nothing else answers a right swipe: the left edge
/// of an open leaf, the whole width of a locked one.
///
/// The system's back swipe misses many of these (#651, traced on iOS 27.3).
/// On an open leaf every row answers with Indent, and its recognizer cancels
/// the back swipe even from the edge: the rows wait for this one. And the
/// back swipe itself refuses a quick flick, or one that climbs a little: when
/// it did not start, this one goes back at the end.
struct BackSwipeEdge: UIViewRepresentable {
    let isReadOnly: Bool
    let goBack: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> Marker {
        let marker = Marker()
        marker.isUserInteractionEnabled = false
        marker.coordinator = context.coordinator
        return marker
    }

    func updateUIView(_ marker: Marker, context: Context) {
        context.coordinator.isReadOnly = isReadOnly
        context.coordinator.goBack = goBack
    }

    static func dismantleUIView(_ marker: Marker, coordinator: Coordinator) { coordinator.detach() }

    /// Released past a quarter of the page, or flicked past half of it.
    nonisolated static func goesBack(dx: CGFloat, predictedDx: CGFloat, width: CGFloat) -> Bool {
        dx > width / 4 || (dx > 0 && predictedDx > width / 2)
    }

    final class Marker: UIView {
        weak var coordinator: Coordinator?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { coordinator?.detach() } else { coordinator?.attach(from: self) }
        }
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var isReadOnly = false
        var goBack: () -> Void = {}
        private weak var navigation: UINavigationController?
        private var isSystemGoingBack = false
        private lazy var recognizer: EdgeSlideRecognizer = {
            let recognizer = EdgeSlideRecognizer(target: self, action: #selector(slid))
            recognizer.delegate = self
            return recognizer
        }()

        func attach(from marker: UIView) {
            var responder: UIResponder? = marker
            while let current = responder, !(current is UIViewController) { responder = current.next }
            guard let controller = responder as? UIViewController, let host = controller.view else { return }
            navigation = controller.navigationController
            host.addGestureRecognizer(recognizer)
        }

        func detach() { recognizer.view?.removeGestureRecognizer(recognizer) }

        @objc private func slid() {
            guard let navigation, let width = recognizer.view?.bounds.width else { return }
            if recognizer.state == .began { isSystemGoingBack = false }
            if isSystemSwiping(in: navigation) { isSystemGoingBack = true }
            guard recognizer.state == .ended, !isSystemGoingBack, navigation.viewControllers.count > 1,
                  BackSwipeEdge.goesBack(
                    dx: recognizer.translation.width, predictedDx: recognizer.predictedTranslationX, width: width)
            else { return }
            goBack()
        }

        /// A system swipe that began decides for itself, falling back
        /// included. A leaf opened from its row has it on its own view, one
        /// opened from another leaf on the navigation controller.
        private func isSystemSwiping(in navigation: UINavigationController) -> Bool {
            let swipes = (recognizer.view?.gestureRecognizers ?? []).filter { $0 is UIPanGestureRecognizer }
                + [navigation.interactivePopGestureRecognizer, navigation.interactiveContentPopGestureRecognizer].compactMap(\.self)
            return navigation.transitionCoordinator != nil
                || swipes.contains { $0.state == .began || $0.state == .changed || $0.state == .ended }
        }

        /// The pager switches the system's edge swipe off while the edge
        /// turns to a previous page.
        private var isEdgeForThePreviousPage: Bool {
            navigation?.interactivePopGestureRecognizer?.isEnabled == false
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let host = gestureRecognizer.view, PageEdge.isFree(touch, in: host) else { return false }
            return touch.location(in: host).x <= PageEdge.leading ? !isEdgeForThePreviousPage : isReadOnly
        }

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            recognizer.translation.width > 0
        }

        /// Beside the system's own, never beside the list's.
        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool {
            !(other.view is UIScrollView)
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            // The list's only: a leaf opened from its row has its back swipe
            // on this very view.
            guard let list = other.view as? UIScrollView else { return false }
            return other is UIPanGestureRecognizer && other !== list.panGestureRecognizer
        }
    }
}
