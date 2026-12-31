import SwiftUI

// MARK: - Hover
//
// The Mac is worked with a pointer: what can be clicked says so before the
// click. One vocabulary, by kind of element — a line of a list, a control, a
// card; a view never writes its own `onHover`. A finger never hovers: the
// iPhone is unchanged, and an iPad with a trackpad answers too.
//
// Here rather than in the design system, which stands above this package:
// the settings live here and need it.

public enum PinkhaHover {
    /// Under the pointer, and on what is open: far enough apart to be told
    /// from each other with low vision.
    public static let veil = 0.10
    public static let openVeil = 0.18
    static let lift: CGFloat = 1.015
    static let motion = Animation.easeOut(duration: 0.12)
}

extension View {
    /// A button or a menu drawn on the page: a rounded veil appears around
    /// it, `outset` points past its words, without moving what stands beside.
    public func pinkhaHoverControl(cornerRadius: CGFloat = 8, outset: CGFloat = 6) -> some View {
        modifier(HoverControl(cornerRadius: cornerRadius, outset: outset))
    }

    /// A card that opens something: veiled, and lifted by a hair. A card as
    /// wide as its page does not lift (`lifts`): it would only tremble.
    public func pinkhaHoverCard(cornerRadius: CGFloat, lifts: Bool = true) -> some View {
        modifier(HoverCard(cornerRadius: cornerRadius, lifts: lifts))
    }

    /// A line of a list, which it paints: under the pointer, and open beside
    /// (`isOpen`). `cardRadius` draws it as a card apart from its neighbours.
    public func pinkhaHoverRow(isOpen: Bool = false, cardRadius: CGFloat? = nil) -> some View {
        modifier(HoverRow(isOpen: isOpen, cardRadius: cardRadius))
    }
}

private struct HoverControl: ViewModifier {
    let cornerRadius: CGFloat
    let outset: CGFloat
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    func body(content: Content) -> some View {
        content
            .background {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(Color.primary.opacity(isHovered && isEnabled ? PinkhaHover.veil : 0))
                    .padding(-outset)
            }
            .animation(PinkhaHover.motion, value: isHovered)
            .onHover { isHovered = $0 }
    }
}

private struct HoverCard: ViewModifier {
    let cornerRadius: CGFloat
    let lifts: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false

    func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(Color.primary.opacity(isHovered ? PinkhaHover.veil : 0))
                    .allowsHitTesting(false)
            }
            .scaleEffect(isHovered && lifts && !reduceMotion ? PinkhaHover.lift : 1)
            .animation(PinkhaHover.motion, value: isHovered)
            .onHover { isHovered = $0 }
    }
}

private struct HoverRow: ViewModifier {
    let isOpen: Bool
    let cardRadius: CGFloat?
    @State private var isHovered = false

    /// What a list leaves around a row's content, which the pointer must
    /// reach too.
    private static let margin = CGSize(width: 16, height: 10)

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Self.margin.width)
            .padding(.vertical, Self.margin.height)
            .contentShape(Rectangle())
            .onHover { isHovered = $0 }
            .padding(.horizontal, -Self.margin.width)
            .padding(.vertical, -Self.margin.height)
            .listRowBackground(background)
    }

    /// `nil` leaves the row its system background.
    private var background: AnyView? {
        let veil = isOpen ? PinkhaHover.openVeil : isHovered ? PinkhaHover.veil : 0
        if cardRadius == nil && veil == 0 { return nil }
        let shape = RoundedRectangle(cornerRadius: cardRadius ?? 0, style: .continuous)
        return AnyView(
            shape.fill(Self.rowColor)
                .overlay(Color.primary.opacity(veil), in: shape)
                .padding(.vertical, cardRadius == nil ? 0 : 3))
    }

    private static var rowColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemGroupedBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}
