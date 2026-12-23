import SwiftUI

/// Lights a card up under the pointer, as the Mac does for what can be
/// clicked. Touch never hovers, so an iPhone never sees it.
public struct HoverHighlight: ViewModifier {
    let cornerRadius: CGFloat
    @State private var isHovered = false

    public init(cornerRadius: CGFloat) {
        self.cornerRadius = cornerRadius
    }

    public func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(Color.primary.opacity(isHovered ? 0.08 : 0))
                    .allowsHitTesting(false)
            }
            .scaleEffect(isHovered ? 1.02 : 1)
            .animation(.easeOut(duration: 0.12), value: isHovered)
            .onHover { isHovered = $0 }
    }
}

extension View {
    /// `HoverHighlight`, on a card with these rounded corners.
    public func pinkhaHoverHighlight(cornerRadius: CGFloat) -> some View {
        modifier(HoverHighlight(cornerRadius: cornerRadius))
    }
}
