import SwiftUI
import UIKit

/// A quick pan to the left on a card. The page's own scroll waits for it to
/// fail, so a vertical move scrolls and a horizontal one swipes, never both.
struct LeftSwipe: UIGestureRecognizerRepresentable {
    let isEnabled: Bool
    let onChange: (CGFloat) -> Void
    let onEnd: (_ translation: CGFloat, _ velocity: CGFloat) -> Void
    let onCancel: () -> Void

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let recognizer = QuickPan()
        recognizer.delegate = context.coordinator
        recognizer.isEnabled = isEnabled
        return recognizer
    }

    func updateUIGestureRecognizer(_ recognizer: UIPanGestureRecognizer, context: Context) {
        recognizer.isEnabled = isEnabled
    }

    func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
        let translation = recognizer.translation(in: nil).x
        switch recognizer.state {
        case .began, .changed: onChange(translation)
        case .ended: onEnd(translation, recognizer.velocity(in: nil).x)
        case .cancelled, .failed: onCancel()
        default: break
        }
    }

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            guard let pan = gestureRecognizer as? QuickPan, !pan.hasBeenHeld else { return false }
            let velocity = pan.velocity(in: nil)
            return velocity.x < 0 && abs(velocity.x) > abs(velocity.y) * 1.5
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            guard let scroll = other.view as? UIScrollView else { return false }
            return other === scroll.panGestureRecognizer
        }
    }
}

/// A finger that rests before it moves wants the drag, not the swipe.
private final class QuickPan: UIPanGestureRecognizer {
    private var touchedAt: TimeInterval?

    var hasBeenHeld: Bool {
        touchedAt.map { ProcessInfo.processInfo.systemUptime - $0 > 0.25 } ?? false
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if touchedAt == nil { touchedAt = touches.first?.timestamp }
        super.touchesBegan(touches, with: event)
    }

    override func reset() {
        touchedAt = nil
        super.reset()
    }
}
