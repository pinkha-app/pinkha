import SwiftUI

/// The small rebound of a button that keeps its place when the tab or the
/// page under it changes. The system plays it inside one navigation bar;
/// from a tab to another, and out of the bar, nothing did (#730).
private struct BounceInPlace: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arrivals = 0

    func body(content: Content) -> some View {
        content
            .keyframeAnimator(initialValue: 1.0, trigger: arrivals) { view, scale in
                view.scaleEffect(scale)
            } keyframes: { _ in
                SpringKeyframe(1.14, duration: 0.16, spring: .snappy)
                SpringKeyframe(1, duration: 0.5, spring: .bouncy(extraBounce: 0.15))
            }
            .onAppear { if !reduceMotion { arrivals += 1 } }
    }
}

public extension View {
    func bouncesInPlace() -> some View { modifier(BounceInPlace()) }
}
