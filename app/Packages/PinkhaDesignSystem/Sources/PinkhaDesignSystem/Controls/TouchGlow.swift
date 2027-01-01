import SwiftUI

/// A light under the finger. It stays under Reduce Motion: it lights up, and
/// moves nothing.
public struct TouchGlow: View {
    private let x: CGFloat
    private let isLit: Bool
    private let radius: CGFloat = 92

    /// `x`: from the middle of what is touched.
    public init(x: CGFloat, isLit: Bool) {
        self.x = x
        self.isLit = isLit
    }

    public var body: some View {
        RadialGradient(
            colors: [.primary.opacity(0.34), .primary.opacity(0.12), .clear], center: .center, startRadius: 0,
            endRadius: radius
        )
        .frame(width: radius * 2, height: radius * 2)
        .scaleEffect(isLit ? 1 : 0.6)
        .opacity(isLit ? 1 : 0)
        .animation(.easeOut(duration: isLit ? 0.08 : 0.5), value: isLit)
        // Born under the finger: without this block, lighting up animated its
        // place too, and it came from where the touch before was.
        .geometryGroup()
        .offset(x: x)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
