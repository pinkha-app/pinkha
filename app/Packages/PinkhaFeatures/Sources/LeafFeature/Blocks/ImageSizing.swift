import SwiftUI
import UIKit
import PinkhaFFI

// ── How large an image block is shown ────────────────────────────────────────

/// The size of a picture on the page, for each width it can be given.
///
/// Two rules: the picture keeps its proportions, and it is never taller than
/// `screenShare` of the screen. A phone screenshot at full width used to be
/// 1.3 screens tall; its full width is now the widest that still fits.
/// The published page has the same rule with another figure (`80vh`): it has
/// no bars over it.
struct ImageSizing: Equatable {
    let picture: CGSize
    let screenHeight: CGFloat

    /// What the navigation bar, the undo pill and the tab bar leave free on an
    /// iPhone: scrolled into place, the whole picture is in view.
    static let screenShare: CGFloat = 0.65
    /// How close to a step a drag has to end to land on it.
    static let snapDistance: CGFloat = 10
    /// The narrowest a drag goes: the handle and a finger still fit.
    static let narrowest: CGFloat = 64

    private var heightPerWidth: CGFloat { picture.height / picture.width }

    private func widest(inColumn column: CGFloat) -> CGFloat {
        min(column, screenHeight * Self.screenShare / heightPerWidth)
    }

    private func shownWidth(of width: ImageWidthFfi, inColumn column: CGFloat) -> CGFloat {
        min(column * width.fraction, widest(inColumn: column))
    }

    func size(of width: ImageWidthFfi, inColumn column: CGFloat) -> CGSize {
        let shown = shownWidth(of: width, inColumn: column)
        return CGSize(width: shown, height: shown * heightPerWidth)
    }

    /// The share of the column the picture really takes, screen limit included.
    func shownFraction(of width: ImageWidthFfi, inColumn column: CGFloat) -> Double {
        column > 0 ? shownWidth(of: width, inColumn: column) / column : width.fraction
    }

    /// The width after dragging the trailing edge by `distance` points: the
    /// step it lands on, or the free width under the finger.
    func width(from start: ImageWidthFfi, draggedBy distance: CGFloat, inColumn column: CGFloat) -> ImageWidthFfi {
        guard column > 0 else { return start }
        let widest = widest(inColumn: column)
        let target = min(max(shownWidth(of: start, inColumn: column) + distance,
                             min(Self.narrowest, widest)), widest)
        // The screen limit is where "full" is for this picture, so it wins
        // over a step that it hides or touches.
        if widest - target <= Self.snapDistance { return .full }
        for step in [ImageWidthFfi.small, .medium]
        where abs(target - column * step.fraction) <= Self.snapDistance {
            return step
        }
        return ImageWidthFfi(pixels: Int((target / column * CGFloat(ImageWidthFfi.columnPixels)).rounded()))
    }

    /// The app window's height. The keyboard does not change it, so pictures
    /// do not shrink while one types.
    @MainActor
    static var currentScreenHeight: CGFloat {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        return scene?.coordinateSpace.bounds.height ?? 800
    }
}

/// Gives its content the picture's size, from the column it is offered. A
/// layout rather than a measured width: the row has its right height at once,
/// so the page does not jump while pictures load.
struct ImageFrame: Layout {
    let sizing: ImageSizing
    let width: ImageWidthFfi

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        sizing.size(of: width, inColumn: proposal.width ?? sizing.picture.width)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for subview in subviews {
            subview.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
        }
    }
}

// ── The handle ───────────────────────────────────────────────────────────────

/// The draggable strip on a picture's trailing edge. In UIKit because it sits
/// among gestures that also want a horizontal drag — the row's swipe actions,
/// the page turn, the list's reordering — and must come before them; a
/// vertical drag is left to the list, which scrolls.
struct ImageResizeHandle: UIViewRepresentable {
    let onDrag: (CGFloat) -> Void
    let onEnd: () -> Void
    let onCancel: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> HandleView {
        let view = HandleView()
        let pan = UIPanGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.panned(_:)))
        pan.maximumNumberOfTouches = 1
        pan.delegate = context.coordinator
        view.addGestureRecognizer(pan)
        return view
    }

    func updateUIView(_ view: HandleView, context: Context) { context.coordinator.handle = self }

    final class HandleView: UIView, OwnsHorizontalDrag {}

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var handle: ImageResizeHandle
        init(_ handle: ImageResizeHandle) { self.handle = handle }

        @objc func panned(_ pan: UIPanGestureRecognizer) {
            // Measured in the window: the strip itself moves with the edge.
            switch pan.state {
            case .began, .changed: handle.onDrag(pan.translation(in: pan.view?.window).x)
            case .ended:           handle.onEnd()
            case .cancelled:       handle.onCancel()
            default:               break
            }
        }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return true }
            let movement = pan.velocity(in: pan.view?.window)
            return abs(movement.x) > abs(movement.y)
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer,
                               shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool { true }
    }
}
