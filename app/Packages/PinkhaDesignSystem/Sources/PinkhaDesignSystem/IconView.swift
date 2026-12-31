import SwiftUI
import PinkhaCore

/// Draws a stored icon — an emoji, an SF Symbol stored as `sf:<name>`, or the
/// clay pot
/// (see `IconKind`). Every screen that shows a leaf, book, shelf or callout
/// icon goes through here, so both kinds render the same way everywhere.
///
/// Sizing: the symbol is set in the same font as the emoji, at the
/// `.medium` image scale. Measured against Apple Color Emoji, that draws a
/// symbol whose ink is within ~10 % of the emoji's at the same point size
/// (`.large` overshoots by ~35 %), and whose layout box is the emoji's —
/// rows keep their height whichever kind the user picked.
///
/// Colour: a symbol has no colour of its own. It takes the primary
/// foreground style with hierarchical layers, so it follows the theme and
/// dark mode like the text beside it — never a fixed white or black.
public struct IconView: View {
    private let kind: IconKind
    private let font: Font
    private let platesSymbol: Bool

    /// Fixed point size, for icons that never followed Dynamic Type
    /// (the 58 pt page icon, the 24 pt callout icon…).
    ///
    /// `platesSymbol` puts a material disc behind a symbol — for icons
    /// drawn over a cover or a gradient, where a one-colour glyph could
    /// vanish into the artwork. An emoji carries its own colours and never
    /// gets one.
    public init(icon: String, size: CGFloat, platesSymbol: Bool = false) {
        self.kind = IconKind.parse(icon)
        self.font = .system(size: size)
        self.platesSymbol = platesSymbol
    }

    /// Text-style size, for icons that scale with Dynamic Type exactly as
    /// the `Text(icon).font(.title2)` they replace.
    public init(icon: String, textStyle: Font.TextStyle, platesSymbol: Bool = false) {
        self.kind = IconKind.parse(icon)
        self.font = .pinkha(textStyle)
        self.platesSymbol = platesSymbol
    }

    public var body: some View {
        switch kind {
        case .emoji(let emoji):
            Text(verbatim: emoji).font(font)
        case .symbol(let name):
            symbol(IconKind.resolvedSymbolName(name))
        case .own(let own):
            // The room of an emoji, whatever the text size.
            Text(verbatim: "🏺").font(font).hidden()
                .overlay { Image(own.assetName).resizable().scaledToFit() }
                .accessibilityElement()
                .accessibilityLabel(Text(own.label))
        case .none:
            EmptyView()
        }
    }

    @ViewBuilder
    private func symbol(_ name: String) -> some View {
        let glyph = Image(systemName: name)
            .font(font)
            .imageScale(.medium)
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(.primary)
        if platesSymbol {
            // `scaleEffect` on the background grows the disc without
            // growing the layout box: the icon keeps the emoji's footprint.
            glyph.background {
                Circle().fill(.thickMaterial).scaleEffect(1.35)
            }
        } else {
            glyph
        }
    }
}

#Preview("Emoji and symbols, both schemes") {
    let icons = ["📝", "sf:book.closed.fill", "sf:lightbulb.fill", "sf:not.a.real.symbol"]
    return VStack(alignment: .leading, spacing: 16) {
        ForEach(icons, id: \.self) { icon in
            HStack(spacing: 12) {
                IconView(icon: icon, textStyle: .title2)
                IconView(icon: icon, size: 58, platesSymbol: true)
                Text(verbatim: icon)
            }
        }
    }
    .padding()
}
