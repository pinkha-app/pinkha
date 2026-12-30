import SwiftUI
import UIKit

/// Keeps the left edge of a leaf for the way back.
///
/// On an open leaf every row answers a right swipe with Indent, and its
/// recognizer cancels the system's back swipe wherever the finger started,
/// the edge included (#651, traced on iOS 27.3). The rows wait for this one,
/// which does nothing but begin beside the back swipe.
struct BackSwipeEdge: UIViewRepresentable {
    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> Marker {
        let marker = Marker()
        marker.isUserInteractionEnabled = false
        marker.coordinator = context.coordinator
        return marker
    }

    func updateUIView(_ marker: Marker, context: Context) {}

    static func dismantleUIView(_ marker: Marker, coordinator: Coordinator) { coordinator.detach() }

    final class Marker: UIView {
        weak var coordinator: Coordinator?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { coordinator?.detach() } else { coordinator?.attach(from: self) }
        }
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        private lazy var recognizer: EdgeSlideRecognizer = {
            let recognizer = EdgeSlideRecognizer(target: nil, action: nil)
            recognizer.delegate = self
            return recognizer
        }()

        func attach(from marker: UIView) {
            var responder: UIResponder? = marker
            while let current = responder, !(current is UIViewController) { responder = current.next }
            guard let host = (responder as? UIViewController)?.view else { return }
            host.addGestureRecognizer(recognizer)
        }

        func detach() { recognizer.view?.removeGestureRecognizer(recognizer) }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let host = gestureRecognizer.view else { return false }
            return touch.location(in: host).x <= PageEdge.leading && PageEdge.isFree(touch, in: host)
        }

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            recognizer.translation.width > 0
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { true }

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
