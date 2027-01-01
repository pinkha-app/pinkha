import SwiftUI
import UIKit

/// The contact, at the instant it happens.
///
/// A `DragGesture(minimumDistance: 0)` learns of a touch about a tenth of a
/// second late: the system first finds out whether the finger scrolls. That
/// is enough for a screen to feel deaf.
///
/// This recognizer recognizes nothing: it watches the finger go by and lets
/// the other gestures decide. For what is seen only — an action always comes
/// from a real gesture.
public struct TouchDown: UIGestureRecognizerRepresentable {
    let onChange: @MainActor (_ isDown: Bool, _ location: CGPoint) -> Void

    /// `location` is in the window's space.
    public init(_ onChange: @escaping @MainActor (_ isDown: Bool, _ location: CGPoint) -> Void) {
        self.onChange = onChange
    }

    public func makeUIGestureRecognizer(context: Context) -> Observer {
        let observer = Observer()
        observer.cancelsTouchesInView = false
        observer.delaysTouchesBegan = false
        observer.delaysTouchesEnded = false
        observer.delegate = context.coordinator
        observer.onChange = onChange
        return observer
    }

    public func updateUIGestureRecognizer(_ observer: Observer, context: Context) { observer.onChange = onChange }

    public func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    public final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        public func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { true }
    }

    public final class Observer: UIGestureRecognizer {
        fileprivate var onChange: @MainActor (Bool, CGPoint) -> Void = { _, _ in }
        private weak var followed: UITouch?

        override public func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            let others = event.allTouches?.subtracting(touches) ?? []
            // One more finger does not count; a finger whose end was lost
            // does not hold the place either.
            if let followed, others.contains(followed) { return }
            guard let touch = touches.first else { return }
            followed = touch
            onChange(true, touch.location(in: nil))
        }

        override public func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches) }
        override public func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches) }

        private func lift(_ touches: Set<UITouch>) {
            guard let followed, touches.contains(followed) else { return }
            let location = followed.location(in: nil)
            self.followed = nil
            onChange(false, location)
            state = .failed
        }

        /// The system may stop everything without a word: the finger must
        /// never stay « down ».
        override public func reset() {
            super.reset()
            guard followed != nil else { return }
            followed = nil
            onChange(false, .zero)
        }
    }
}
