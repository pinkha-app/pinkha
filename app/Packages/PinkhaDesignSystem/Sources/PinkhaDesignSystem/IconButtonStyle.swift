import SwiftUI
import PinkhaCore

/// The button behind a leaf's, a book's or a callout's icon.
///
/// Unlike `.plain`, it does not dim when disabled: locking a page stops its
/// icon from being changed, and must not make it look switched off.
public struct IconButtonStyle: ButtonStyle {
    public init() {}

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.5 : 1)
            .pinkhaHoverControl(cornerRadius: 12, outset: 4)
    }
}

extension ButtonStyle where Self == IconButtonStyle {
    public static var icon: IconButtonStyle { IconButtonStyle() }
}

/// The quiet actions under a header: "Change cover", "Change icon".
///
/// An explicit style is what keeps them apart: two buttons left in the
/// automatic style in one list row both fire, wherever the row is touched.
public struct HeaderActionButtonStyle: ButtonStyle {
    public init() {}

    /// Touchable beyond the words without taking more room in the page.
    private static let reach: CGFloat = 8

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.pinkha(.subheadline))
            // A list row sets a label's words far from its icon.
            .labelIconToTitleSpacing(6)
            .padding(.vertical, Self.reach)
            .contentShape(.rect)
            .padding(.vertical, -Self.reach)
            .opacity(configuration.isPressed ? 0.5 : 1)
            .pinkhaHoverControl()
    }
}

extension ButtonStyle where Self == HeaderActionButtonStyle {
    public static var headerAction: HeaderActionButtonStyle { HeaderActionButtonStyle() }
}
