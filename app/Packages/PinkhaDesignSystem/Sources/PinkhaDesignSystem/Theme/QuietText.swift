import SwiftUI
import UIKit

/// How far a piece of secondary text steps back from the main text.
public enum QuietLevel {
    /// Dates, descriptions: `.secondary` on iPhone and iPad.
    case secondary
    /// Hints such as « New block »: `.tertiary` on iPhone and iPad.
    case tertiary
}

extension View {
    /// Secondary text that stays readable on the Mac.
    ///
    /// The Mac's dark mode draws `.secondary` and `.tertiary` text at a peak
    /// of about 70 and 85 on 255, over a page near 30 — under 3:1, unreadable
    /// for low vision (measured on the Mac build, 2026-12-24). There it
    /// becomes the main colour at 80 % and 70 %, about 12:1 and 9:1. iPhone
    /// and iPad keep the system's styles, which follow their own Increase
    /// Contrast setting. The idiom never changes while the app runs.
    @ViewBuilder
    public func pinkhaQuiet(_ level: QuietLevel = .secondary) -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            foregroundStyle(Color.primary.opacity(level == .secondary ? 0.8 : 0.7))
        } else {
            switch level {
            case .secondary: foregroundStyle(.secondary)
            case .tertiary: foregroundStyle(.tertiary)
            }
        }
    }
}

extension View {
    /// For a menu whose label is already an arrow. The Mac draws its own
    /// beside a menu's label, which makes two; iOS draws none, so the iPhone
    /// is left as it was.
    ///
    /// Only where the label is the arrow: elsewhere the Mac's arrow is the
    /// only sign that a click opens a menu (the « List » view picker drops the
    /// arrow from its label on the Mac). Toolbar menus are drawn by UIKit and
    /// ignore this.
    @ViewBuilder
    public func pinkhaHidesMacMenuIndicator() -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            menuIndicator(.hidden)
        } else {
            self
        }
    }
}

/// A text field's placeholder that stays readable on the Mac, where the
/// system's placeholder grey ignores `pinkhaQuiet`. `nil` elsewhere, which
/// keeps the system's placeholder: the iPhone is left as it was.
public enum QuietPrompt {
    public static func text(_ key: LocalizedStringKey) -> Text? {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return nil }
        return Text(key).foregroundStyle(Color.primary.opacity(0.7))
    }
}

extension View {
    /// The main text of a list in a split view's first column, on the Mac.
    ///
    /// There the column is drawn like a sidebar, and its default text comes
    /// out grey — darker than the dates beneath it once those use
    /// `pinkhaQuiet` (measured on the Mac build, 2026-12-24). A plain colour
    /// as the default foreground keeps titles at full strength; explicit
    /// styles inside (`.secondary`, accents) keep their own. Mac only.
    @ViewBuilder
    public func pinkhaMacListText() -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            foregroundStyle(Color.primary)
        } else {
            self
        }
    }
}
