import SwiftUI
import UIKit

/// Where each verse is on screen, asked for only while a finger is held:
/// following every row at each frame of a scroll would cost far more.
@MainActor
final class VersePlaces {
    fileprivate let markers = NSHashTable<VerseMarker.Mark>.weakObjects()

    /// The verse at the height of `point`, in the window's coordinates; the
    /// nearest one when the finger is past the first or the last.
    func verse(at point: CGPoint) -> Int? {
        markers.allObjects
            .filter(\.isOnScreen)
            .map { (verse: $0.verse, distance: $0.distance(to: point.y)) }
            .min { $0.distance < $1.distance }?
            .verse
    }
}

/// Lies behind a verse's row, to know its place.
struct VerseMarker: UIViewRepresentable {
    let verse: Int
    let places: VersePlaces

    final class Mark: UIView {
        var verse = 0

        /// A list keeps the rows it no longer shows, hidden, to use them again.
        var isOnScreen: Bool {
            guard let window, !bounds.isEmpty,
                  !sequence(first: self as UIView, next: \.superview).contains(where: \.isHidden)
            else { return false }
            return convert(bounds, to: nil).intersects(window.bounds)
        }

        func distance(to y: CGFloat) -> CGFloat {
            let frame = convert(bounds, to: nil)
            return max(frame.minY - y, y - frame.maxY, 0)
        }
    }

    func makeUIView(context: Context) -> Mark {
        let mark = Mark()
        mark.isUserInteractionEnabled = false
        places.markers.add(mark)
        return mark
    }

    func updateUIView(_ mark: Mark, context: Context) { mark.verse = verse }
}

/// A finger held on a verse selects every verse that comes under it, whether
/// it slides itself or another finger scrolls the list beneath it.
struct HeldVerseSelection: UIGestureRecognizerRepresentable {
    enum Phase { case began, moved, ended }

    /// The finger's place in the window, at each frame while it is held.
    let onHold: @MainActor (Phase, CGPoint) -> Void

    func makeUIGestureRecognizer(context: Context) -> HeldFinger {
        let held = HeldFinger()
        held.delegate = context.coordinator
        held.onHold = onHold
        return held
    }

    func updateUIGestureRecognizer(_ held: HeldFinger, context: Context) { held.onHold = onHold }

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        /// The list may start to scroll before the hold is one. Everything
        /// else, the row's own touch included, gives way.
        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { other is UIPanGestureRecognizer && other.view is UIScrollView }
    }
}

/// A long press of one finger, under which a second one scrolls the list.
///
/// The list cannot do it alone: its pan followed the held finger and, once it
/// has given it up, the system offers it no other until every finger is lifted
/// (measured on iOS 27.3: failed, and absent from the second touch).
final class HeldFinger: UIGestureRecognizer {
    fileprivate var onHold: @MainActor (HeldVerseSelection.Phase, CGPoint) -> Void = { _, _ in }

    private static let delay: TimeInterval = 0.35
    private static let slop: CGFloat = 10

    private var finger: UITouch?
    private var start = CGPoint.zero
    private var wait: Timer?
    private var frames: CADisplayLink?
    private weak var list: UIScrollView?
    private var scroll: FollowedScroll?

    /// Nothing that answers to the first contact takes the finger away.
    override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        var others = touches
        if finger == nil, let first = others.popFirst() {
            finger = first
            start = first.location(in: nil)
            let wait = Timer(timeInterval: Self.delay, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated { self?.hold() }
            }
            RunLoop.main.add(wait, forMode: .common)
            self.wait = wait
        }
        guard let other = others.first else { return }
        if frames == nil {
            // Two fingers before the hold: a gesture of another kind.
            state = .failed
        } else if scroll?.finger == nil {
            scroll = FollowedScroll(finger: other)
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard state == .possible, let finger else { return }
        let place = finger.location(in: nil)
        if hypot(place.x - start.x, place.y - start.y) > Self.slop { state = .failed }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches, as: .ended) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(touches, as: .cancelled) }

    private func lift(_ touches: Set<UITouch>, as end: UIGestureRecognizer.State) {
        if let other = scroll?.finger, touches.contains(other) { scroll?.finger = nil }
        guard let finger, touches.contains(finger) else { return }
        state = state == .possible ? .failed : end
    }

    override func reset() {
        super.reset()
        wait?.invalidate()
        if frames != nil { onHold(.ended, .zero) }
        frames?.invalidate()
        (finger, wait, frames, scroll) = (nil, nil, nil, nil)
    }

    private func hold() {
        guard state == .possible, let finger else { return }
        list = sequence(first: finger.view, next: { $0?.superview }).lazy.compactMap { $0 as? UIScrollView }.first
        // Turned off and on, the pan lets go of the finger: sliding it
        // selects, and does not scroll.
        list?.panGestureRecognizer.isEnabled = false
        list?.panGestureRecognizer.isEnabled = true
        state = .began
        onHold(.began, finger.location(in: nil))
        // At each frame, and not at each move: the list may slide under a
        // finger that stays still.
        let frames = CADisplayLink(target: self, selector: #selector(follow))
        frames.add(to: .main, forMode: .common)
        self.frames = frames
    }

    @objc private func follow(_ frames: CADisplayLink) {
        guard let finger else { return }
        if let list, let distance = scroll?.step(over: frames.targetTimestamp - frames.timestamp) {
            let top = -list.adjustedContentInset.top
            let bottom = max(top, list.contentSize.height + list.adjustedContentInset.bottom - list.bounds.height)
            list.contentOffset.y = min(max(list.contentOffset.y - distance, top), bottom)
        }
        onHold(.moved, finger.location(in: nil))
    }
}

/// A list that follows a finger, then slows down by itself.
@MainActor
private struct FollowedScroll {
    /// `nil` once lifted.
    var finger: UITouch?
    private var height: CGFloat
    private var velocity: CGFloat = 0

    init(finger: UITouch) {
        self.finger = finger
        height = finger.location(in: nil).y
    }

    /// How far the list goes during a frame.
    mutating func step(over duration: TimeInterval) -> CGFloat {
        guard let finger else {
            velocity *= pow(UIScrollView.DecelerationRate.normal.rawValue, duration * 1000)
            return velocity * duration
        }
        let now = finger.location(in: nil).y
        defer { height = now }
        // Smoothed: the last frame before a finger lifts often has no move.
        velocity = velocity * 0.6 + (now - height) / max(duration, 0.001) * 0.4
        return now - height
    }
}
