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
            labelStyle(NeutralIconLabelStyle())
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

private struct NeutralIconLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        Label {
            configuration.title
        } icon: {
            // The system's size and column, which a style of our own loses.
            configuration.icon
                .foregroundStyle(.primary)
                .imageScale(.large)
                .frame(width: MacTextSize.metric(26))
        }
        // Without it the label would take this very style again.
        .labelStyle(.titleAndIcon)
    }
}
