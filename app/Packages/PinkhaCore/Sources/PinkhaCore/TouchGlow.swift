import SwiftUI

/// A light under the finger. It stays under Reduce Motion: it lights up, and
/// moves nothing.
public struct TouchGlow: View {
    private let isLit: Bool
    private let radius: CGFloat
    private let intensity: Double

    public init(isLit: Bool, radius: CGFloat, intensity: Double = 1) {
        self.isLit = isLit
        self.radius = radius
        self.intensity = intensity
    }

    public var body: some View {
        RadialGradient(
            colors: [.primary.opacity(0.34), .primary.opacity(0.12), .clear], center: .center, startRadius: 0,
            endRadius: radius
        )
        .frame(width: radius * 2, height: radius * 2)
        .scaleEffect(isLit ? 1 : 0.6)
        .opacity(isLit ? intensity : 0)
        .animation(.easeOut(duration: isLit ? 0.08 : 0.5), value: isLit)
        // Born under the finger: without this block, lighting up animated its
        // place too, and it came from where the touch before was.
        .geometryGroup()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
