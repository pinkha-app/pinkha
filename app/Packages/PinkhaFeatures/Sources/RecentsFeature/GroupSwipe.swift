import PinkhaCore
import SwiftUI
import UIKit

/// Sliding on the page changes group.
///
/// Two gestures keep what is theirs: a card pushed to the left closes
/// (`LeftSwipe`), and the row of pinned cards scrolls.
struct GroupSwipe: UIGestureRecognizerRepresentable {
    let canBegin: () -> Bool
    let onBegin: () -> Void
    /// In points, positive towards the next group.
    let onChange: (CGFloat) -> Void
    let onEnd: (_ translation: CGFloat, _ velocity: CGFloat) -> Void

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let recognizer = UIPanGestureRecognizer()
        recognizer.maximumNumberOfTouches = 1
        // Two fingers on the Mac's trackpad. A scroll event reaches no pan
        // recognizer unless it asks for it.
        if Platform.isMac { recognizer.allowedScrollTypesMask = .continuous }
        recognizer.delegate = context.coordinator
        return recognizer
    }

    func updateUIGestureRecognizer(_ recognizer: UIPanGestureRecognizer, context: Context) {
        context.coordinator.canBegin = canBegin
    }

    func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
        let translation = -recognizer.translation(in: nil).x
        switch recognizer.state {
        case .began:
            onBegin()
            // The first points went into telling what the gesture was: the
            // page does not catch up with them in a jump.
            recognizer.setTranslation(.zero, in: nil)
        case .changed: onChange(translation)
        case .ended: onEnd(translation, -recognizer.velocity(in: nil).x)
        case .cancelled, .failed: onEnd(translation, 0)
        default: break
        }
    }

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator(canBegin: canBegin) }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var canBegin: () -> Bool

        init(canBegin: @escaping () -> Bool) { self.canBegin = canBegin }

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            guard let pan = gestureRecognizer as? UIPanGestureRecognizer else { return false }
            let velocity = pan.velocity(in: nil)
            return abs(velocity.x) > abs(velocity.y) * 1.2 && canBegin()
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRequireFailureOf other: UIGestureRecognizer
        ) -> Bool { other is QuickPan || isSidewaysScroll(other) }

        /// The grid's own scroll waits for the verdict, which comes with the
        /// first points.
        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            guard let scroll = other.view as? UIScrollView else { return false }
            return other === scroll.panGestureRecognizer && !isSidewaysScroll(other)
        }

        private func isSidewaysScroll(_ other: UIGestureRecognizer) -> Bool {
            guard let scroll = other.view as? UIScrollView, other === scroll.panGestureRecognizer
            else { return false }
            return scroll.contentSize.width > scroll.bounds.width + 1
        }
    }
}
