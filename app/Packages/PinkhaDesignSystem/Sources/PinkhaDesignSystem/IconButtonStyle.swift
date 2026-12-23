import SwiftUI

/// The button behind a leaf's, a book's or a callout's icon.
///
/// Unlike `.plain`, it does not dim when disabled: locking a page stops its
/// icon from being changed, and must not make it look switched off.
public struct IconButtonStyle: ButtonStyle {
    public init() {}

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.5 : 1)
    }
}

extension ButtonStyle where Self == IconButtonStyle {
    public static var icon: IconButtonStyle { IconButtonStyle() }
}
