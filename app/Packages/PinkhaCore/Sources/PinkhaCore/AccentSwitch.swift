import SwiftUI

/// A switch takes the colour the user picked, on every screen. Most screens
/// are neutral (`.tint(.primary)`), and a switch that inherits it is white on
/// white in dark mode: its knob disappears.
private struct AccentSwitch: ViewModifier {
    @Environment(AppSettings.self) private var settings: AppSettings?

    func body(content: Content) -> some View {
        content.tint(settings?.accentColor)
    }
}

public extension View {
    func accentSwitch() -> some View { modifier(AccentSwitch()) }
}
