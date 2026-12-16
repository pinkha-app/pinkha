import SwiftUI
import PinkhaCore
import PinkhaDesignSystem

/// The two colours of the page a leaf is painted on: its paper and its ink.
///
/// The page turn draws around the leaf — the strip a sliding page uncovers,
/// the label in its fold — and those must be the leaf's own colours, or the
/// edge of the page shows. The leaf resolves its theme itself (per-leaf theme,
/// dark variant, ambient light), so it publishes the result rather than
/// letting a second place compute it and drift.
public struct LeafPageSurface: Equatable, Sendable {
    public var paper: Color
    public var ink: Color

    /// Before the first leaf has reported: the app's own surface and label,
    /// left dynamic so the very first frame already follows light or dark.
    static let fallback = LeafPageSurface(paper: Color.pinkhaSurface, ink: Color.primary)
}

struct LeafPageSurfaceKey: PreferenceKey {
    static let defaultValue: LeafPageSurface? = nil

    static func reduce(value: inout LeafPageSurface?, nextValue: () -> LeafPageSurface?) {
        value = value ?? nextValue()
    }
}

extension LeafView {
    /// Mirrors the background layer at the root of `body`, and the ink the
    /// title uses — same expressions, same fallbacks.
    var pageSurface: LeafPageSurface {
        let dark = effectiveThemeDarkVariant
        return LeafPageSurface(
            paper: effectiveTheme.effectiveBackgroundColor(darkVariant: dark)
                ?? Color.pinkhaSurface(dark: dark),
            ink: effectiveTheme.effectiveForegroundColor(darkVariant: dark)
                ?? Color.pinkhaLabel(dark: dark)
        )
    }
}
