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
