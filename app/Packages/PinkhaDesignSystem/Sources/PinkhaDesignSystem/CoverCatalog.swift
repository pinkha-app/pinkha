import SwiftUI

// ── Built-in cover catalogue ─────────────────────────────────────────────────

/// One built-in cover: the identifier stored on `Leaf.cover` / `Book.cover`,
/// its display name, and the gradient it paints.
///
/// The catalogue used to be copied in four places — the leaf editor, the book
/// header, the create-leaf sheet and `CoverImageView`. The copies drifted:
/// `CoverImageView` never learnt Nebula, so a Nebula leaf showed a grey card
/// on the home screen while its editor showed a starry sky. Adding a cover
/// meant four edits, and missing one gave a blank cover in that screen only.
/// Now every screen reads `CoverPreset.all`, and `CoverGradient` paints them.
public struct CoverPreset: Identifiable, Equatable, Sendable {
    /// The value stored on the model, e.g. `"cover.clay"`.
    public let id: String
    /// English name, also the key into `Localizable.xcstrings`.
    public let name: String
    /// Gradient stops, top-leading to bottom-trailing.
    public let colors: [Color]
    /// Nebula paints a field of stars over its gradient.
    public let starry: Bool

    /// The name as a localization key. `Button(String)` and `Text(String)`
    /// skip the string catalogue; a `LocalizedStringKey` goes through it.
    public var label: LocalizedStringKey { LocalizedStringKey(name) }

    public static let nebula = CoverPreset(
        id: "cover.nebula", name: "Nebula",
        colors: [Color(red: 0.02, green: 0.02, blue: 0.09),
                 Color(red: 0.16, green: 0.25, blue: 0.55),
                 Color(red: 0.95, green: 0.58, blue: 0.28)],
        starry: true)
    public static let aurora = CoverPreset(
        id: "cover.aurora", name: "Aurora", colors: [.green, .cyan, .purple], starry: false)
    public static let forest = CoverPreset(
        id: "cover.forest", name: "Forest",
        colors: [Color(red: 0.05, green: 0.20, blue: 0.14), .green,
                 Color(red: 0.70, green: 0.84, blue: 0.55)],
        starry: false)
    public static let sunset = CoverPreset(
        id: "cover.sunset", name: "Sunset", colors: [.orange, .pink, .purple], starry: false)
    public static let ocean = CoverPreset(
        id: "cover.ocean", name: "Ocean",
        colors: [.blue, .cyan, Color(red: 0.05, green: 0.08, blue: 0.25)],
        starry: false)
    /// The terracotta of the bowl and of pinkha.app: #E0AD7E → #A86838 → #5C321A.
    public static let clay = CoverPreset(
        id: "cover.clay", name: "Clay",
        colors: [Color(red: 0.878, green: 0.678, blue: 0.494),
                 Color(red: 0.659, green: 0.408, blue: 0.220),
                 Color(red: 0.361, green: 0.196, blue: 0.102)],
        starry: false)

    /// Every built-in cover, in picker order.
    public static let all: [CoverPreset] = [nebula, aurora, forest, sunset, ocean, clay]

    /// The preset an identifier names, or `nil` for anything else (a file,
    /// a URL, or an identifier this build does not know).
    public static func named(_ id: String) -> CoverPreset? {
        all.first { $0.id == id }
    }
}

/// Paints a built-in cover. The one place a preset becomes pixels.
public struct CoverGradient: View {
    public let preset: CoverPreset
    public init(_ preset: CoverPreset) { self.preset = preset }

    public var body: some View {
        ZStack {
            LinearGradient(colors: preset.colors,
                           startPoint: .topLeading, endPoint: .bottomTrailing)
            if preset.starry {
                // Deterministic positions: the same sky on every render.
                Canvas { context, size in
                    for i in 0..<48 {
                        let x = CGFloat((i * 53) % 997) / 997 * size.width
                        let y = CGFloat((i * 97) % 571) / 571 * size.height
                        let d = CGFloat((i % 3) + 1)
                        context.fill(Path(ellipseIn: CGRect(x: x, y: y, width: d, height: d)),
                                     with: .color(.white.opacity(i % 5 == 0 ? 0.95 : 0.55)))
                    }
                }
            }
        }
    }
}
