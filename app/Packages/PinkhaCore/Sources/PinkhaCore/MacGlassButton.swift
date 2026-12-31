import SwiftUI

/// The iPhone and the iPad draw these as they should already; nothing below
/// changes anything there.
public extension View {
    /// A sheet's « Done » or « Cancel »: the Mac draws it flat. Write it
    /// before `.tint(…)`, which would otherwise paint the whole glass.
    @ViewBuilder
    func macGlassButton() -> some View {
        if Platform.isMac {
            buttonStyle(.glass).controlSize(.large).tint(nil)
        } else {
            self
        }
    }

    /// The Mac paints the icons of list rows in the system's accent colour,
    /// deaf to `tint` and `listItemTint`; the iPhone leaves them neutral.
    /// Not for a whole window: toolbar labels would grow their words back.
    @ViewBuilder
    func macNeutralRowIcons() -> some View {
        if Platform.isMac {
            labelStyle(RowIconLabelStyle(icon: .primary))
        } else {
            self
        }
    }

    /// Row icons in the app's accent, as on the iPhone: the Mac gives a list
    /// row's icon the system's accent instead.
    @ViewBuilder
    func macAccentRowIcons() -> some View {
        if Platform.isMac {
            labelStyle(RowIconLabelStyle(icon: .tint))
        } else {
            self
        }
    }

    /// A menu that is a row of a list: the Mac draws it as a pop-up button.
    @ViewBuilder
    func macMenuRow() -> some View {
        if Platform.isMac {
            menuStyle(.button).buttonStyle(.plain)
        } else {
            self
        }
    }
}

private struct RowIconLabelStyle<Ink: ShapeStyle>: LabelStyle {
    let icon: Ink


    func makeBody(configuration: Configuration) -> some View {
        // A row of our own: the system's size and column are lost with a
        // custom style, and a nested `Label` leaves the word on the icon.
        HStack(spacing: MacTextSize.metric(14)) {
            configuration.icon
                .foregroundStyle(icon)
                .imageScale(.large)
                .frame(width: MacTextSize.metric(30))
            configuration.title
        }
    }
}
