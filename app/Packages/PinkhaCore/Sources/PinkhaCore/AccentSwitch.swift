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

/// A calendar marks its day with the tint: neutral, the day would be written
/// white on white in dark mode.
private struct AccentCalendar: ViewModifier {
    @Environment(AppSettings.self) private var settings: AppSettings?

    func body(content: Content) -> some View {
        content.tint(settings?.accentColor)
    }
}

public extension View {
    func accentCalendar() -> some View { modifier(AccentCalendar()) }

    func accentSwitch() -> some View { modifier(AccentSwitch()) }
}
