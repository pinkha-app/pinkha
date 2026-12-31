import SwiftUI

/// Children side by side, going to the next line when the width runs out.
public struct WrappingRow: Layout {
    private let spacing: CGFloat

    public init(spacing: CGFloat = 8) { self.spacing = spacing }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arranged(subviews, in: proposal.width ?? .infinity).size
    }

    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (child, frame) in zip(subviews, arranged(subviews, in: bounds.width).frames) {
            child.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                        proposal: ProposedViewSize(frame.size))
        }
    }

    private func arranged(_ subviews: Subviews, in width: CGFloat) -> (frames: [CGRect], size: CGSize) {
        var frames: [CGRect] = []
        var origin = CGPoint.zero
        var lineHeight: CGFloat = 0
        for child in subviews {
            var size = child.sizeThatFits(.unspecified)
            if size.width > width { size = child.sizeThatFits(ProposedViewSize(width: width, height: nil)) }
            if origin.x > 0, origin.x + size.width > width {
                origin = CGPoint(x: 0, y: origin.y + lineHeight + spacing)
                lineHeight = 0
            }
            frames.append(CGRect(origin: origin, size: size))
            origin.x += size.width + spacing
            lineHeight = max(lineHeight, size.height)
        }
        return (frames, CGSize(width: frames.map(\.maxX).max() ?? 0, height: origin.y + lineHeight))
    }
}
