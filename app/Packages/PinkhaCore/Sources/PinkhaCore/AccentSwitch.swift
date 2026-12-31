import SwiftUI

/// Every switch of the app: the iPhone's sliding switch, in the colour the
/// user picked. Left alone, the Mac draws a checkbox; and most screens are
/// neutral (`.tint(.primary)`), where a switch is white on white in dark mode.
private struct AccentSwitch: ViewModifier {
    @Environment(AppSettings.self) private var settings: AppSettings?

    func body(content: Content) -> some View {
        content.toggleStyle(.switch).tint(settings?.accentColor)
    }
}

public extension View {
    func accentSwitch() -> some View { modifier(AccentSwitch()) }
}
