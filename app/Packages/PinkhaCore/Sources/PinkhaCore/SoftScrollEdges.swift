import SwiftUI

/// Content dissolves under the bars instead of being cut off.
///
/// iOS 26 gives every scroll view a *scroll edge effect* where floating
/// chrome — the navigation bar, the tab bar, a bottom toolbar — overlaps
/// it. Its default style is `automatic`, and the system resolves that to
/// `hard` (a near-opaque cut with a dividing line) for some screens, lists
/// with pinned section headers among them. The author asked for the soft
/// fade everywhere (2026-12-17: « je veux du flou, du fondu »).
///
/// ## The scroll view owns the edge
///
/// The effect belongs to the **scroll view**, not to the bar above it.
/// `UINavigationBarAppearance` — transparent or default background — does
/// not change it; ONT measured that at equal pixels before settling on
/// this modifier. UIKit's spelling is `scrollView.topEdgeEffect.style`.
///
/// ## Where it is applied
///
/// `scrollEdgeEffectStyle(_:for:)` configures "scroll views within this
/// hierarchy": one call at the root of `ContentView` covers every tab and
/// every pushed screen. A presented sheet does **not** inherit it (measured
/// on iOS 27.2, `SoftScrollEdgesTests`), so each scrolling sheet applies it
/// once at its own root — inside the sheet's type, never at the call site,
/// so a sheet presented from several places gets it everywhere. Lives in
/// PinkhaCore because some of those sheets (Settings, Backup) do too.
///
/// ## Top and bottom
///
/// The system draws the effect "at both edges of the scroll view in the
/// scrolling direction" — the top under the navigation bar, the bottom
/// under the tab bar and the accessory bubbles. Both get the same style so
/// the two ends of a screen agree. A pinned section header keeps its own
/// background under the bar, which is what keeps it readable.
///
/// The style is a rendering property: it changes no safe-area inset and no
/// layout, so it cannot feed the leaf editor's inset loop (see
/// `LeafNavBarMinimizationModifier`).
public extension View {
    func pinkhaSoftScrollEdges() -> some View {
        scrollEdgeEffectStyle(.soft, for: .vertical)
    }
}
