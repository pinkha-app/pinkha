#if canImport(UIKit)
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
    public enum Space { case window, view }

    let space: Space
    let yieldsToScrolling: Bool
    let onChange: @MainActor (_ isDown: Bool, _ location: CGPoint) -> Void

    /// In a list, ask for `.view`: following the place of each row on screen
    /// would compute it again at each frame of a scroll.
    ///
    /// `yieldsToScrolling`: ignore the finger that stops a moving list, and
    /// let go of the one that starts to slide.
    public init(
        in space: Space = .window, yieldsToScrolling: Bool = false,
        _ onChange: @escaping @MainActor (_ isDown: Bool, _ location: CGPoint) -> Void
    ) {
        self.space = space
        self.yieldsToScrolling = yieldsToScrolling
        self.onChange = onChange
    }

    public func makeUIGestureRecognizer(context: Context) -> Observer {
        let observer = Observer()
        observer.cancelsTouchesInView = false
        observer.delaysTouchesBegan = false
        observer.delaysTouchesEnded = false
        observer.delegate = context.coordinator
        observer.yieldsToScrolling = yieldsToScrolling
        observer.onChange = reporting(through: context.converter)
        return observer
    }

    public func updateUIGestureRecognizer(_ observer: Observer, context: Context) {
        observer.onChange = reporting(through: context.converter)
    }

    private func reporting(through converter: CoordinateSpaceConverter) -> @MainActor (Bool, CGPoint) -> Void {
        switch space {
        case .window: onChange
        case .view: { isDown, location in onChange(isDown, converter.convert(globalPoint: location)) }
        }
    }

    public func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    public final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        public func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { true }
    }

    public class Observer: UIGestureRecognizer {
        fileprivate var onChange: @MainActor (Bool, CGPoint) -> Void = { _, _ in }
        var yieldsToScrolling = false
        private weak var followed: UITouch?
        private var start = CGPoint.zero

        /// How much a still finger trembles.
        public static let slop: CGFloat = 8

        override public func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            let others = event.allTouches?.subtracting(touches) ?? []
            // One more finger does not count; a finger whose end was lost
            // does not hold the place either.
            if let followed, others.contains(followed) { return }
            guard let touch = touches.first, !(yieldsToScrolling && isOverMovingList(touch)) else {
                // Over, and not only ignored: a recognizer left waiting holds
                // the others back, and the list would not scroll any more.
                state = .failed
                return
            }
            followed = touch
            start = touch.location(in: nil)
            onChange(true, start)
        }

        override public func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
            guard yieldsToScrolling, let followed, touches.contains(followed) else { return }
            let location = followed.location(in: nil)
            if hypot(location.x - start.x, location.y - start.y) > Self.slop { lift(touches) }
        }

        private func isOverMovingList(_ touch: UITouch) -> Bool {
            var view = touch.view
            while let current = view {
                if let list = current as? UIScrollView, list.isDecelerating || list.isDragging { return true }
                view = current.superview
            }
            return false
        }

        override public func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches) }
        override public func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches) }

        private func lift(_ touches: Set<UITouch>) {
            guard let followed else {
                state = .failed
                return
            }
            guard touches.contains(followed) else { return }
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
#endif
