import SwiftUI

/// The system's glass stretch, for a button that keeps its place when the tab
/// or the page under it changes. The system plays it inside one navigation
/// bar only (#730).
private struct BounceInPlace: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arrivals = 0

    func body(content: Content) -> some View {
        content
            .keyframeAnimator(initialValue: 1.0, trigger: arrivals) { view, scale in
                view.scaleEffect(scale)
            } keyframes: { _ in
                KeyframeTrack {
                    for (step, previous) in zip(GlassStretch.steps.dropFirst(), GlassStretch.steps) {
                        LinearKeyframe(step.scale, duration: step.time - previous.time)
                    }
                }
            }
            .onAppear { if !reduceMotion { arrivals += 1 } }
    }
}

public extension View {
    func bouncesInPlace() -> some View { modifier(BounceInPlace()) }
}
