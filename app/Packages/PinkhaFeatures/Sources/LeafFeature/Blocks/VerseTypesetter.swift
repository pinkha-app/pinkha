import SwiftUI
import UIKit
import PinkhaFFI

/// Sets a verse of the ONT Bible like its own reader: the number raised,
/// transliterated Hebrew in Literata Italic at the height of the text around
/// it, the Hebrew script after it, comments closed as `[…]`.
struct VerseTypesetter {
    let bodyFont: UIFont
    let accent: Color
    /// The comments shown in full; `nil` where none can be opened.
    var openGlosses: Set<GlossKey>?

    private var bodySize: CGFloat { bodyFont.pointSize }
    private var glossSize: CGFloat { bodySize * 0.86 }

    private func transliterationFont(inGloss: Bool) -> Font {
        let neighbour = inGloss ? UIFont.systemFont(ofSize: glossSize) : bodyFont
        return Font(Self.transliterationFont(nextTo: neighbour))
    }

    /// Literata Italic, its lowercase letters as tall as `neighbour`'s.
    static func transliterationFont(nextTo neighbour: UIFont) -> UIFont {
        guard let literata = UIFont(name: "Literata-Italic", size: neighbour.pointSize),
              literata.xHeight > 0
        else { return .italicSystemFont(ofSize: neighbour.pointSize) }
        return literata.withSize(neighbour.pointSize * neighbour.xHeight / literata.xHeight)
    }

    func attributed(_ verse: PassageVerseFfi) -> AttributedString {
        var out = AttributedString()
        var number = AttributedString("\(verse.n)\u{00A0}")
        number.font = .system(size: bodySize * 0.62)
        number.baselineOffset = bodySize * 0.33
        number.foregroundColor = accent
        out += number

        var glossIndex = 0
        for run in verse.runs {
            if case .gloss(let inner) = run {
                out += gloss(inner, key: GlossKey(verse: verse.n, index: glossIndex))
                glossIndex += 1
            } else {
                out += piece(run)
            }
        }
        return out
    }

    private func piece(_ run: PassageRunFfi, inGloss: Bool = false) -> AttributedString {
        switch run {
        case .text(let text, let italic, let strong, let tone):
            var s = AttributedString(text)
            if tone == .term || tone == .name {
                // Hebrew in Latin letters: its own font and its colour say so.
                s.font = transliterationFont(inGloss: inGloss)
            } else {
                s.font = inGloss ? .system(size: glossSize) : Font(bodyFont)
                var intent: InlinePresentationIntent = []
                if italic { intent.insert(.emphasized) }
                if strong { intent.insert(.stronglyEmphasized) }
                if !intent.isEmpty { s.inlinePresentationIntent = intent }
            }
            switch tone {
            case .term:           s.foregroundColor = accent
            case .name:           s.foregroundColor = Color.orange
            case .crossReference:
                s.foregroundColor = Color.secondary
                s.underlineStyle = .init(pattern: .dot)
            case .plain:
                if inGloss { s.foregroundColor = Color.secondary }
            }
            return s
        case .hebrew(let transliteration, let hebrew):
            // First Strong Isolate … Pop Directional Isolate: the Hebrew runs
            // right to left without dragging the French punctuation after it
            // to the wrong side — the web reader's `dir="rtl"`, in Unicode.
            let isolated = "\u{2068}\(hebrew)\u{2069}"
            var s = AttributedString(transliteration.map { "(\($0) / \(isolated))" } ?? isolated)
            s.font = .system(size: glossSize)
            s.foregroundColor = Color.secondary
            if let transliteration {
                // The square script stays in its own font: Literata has none.
                if let range = s.range(of: transliteration) {
                    s[range].font = transliterationFont(inGloss: true)
                }
            }
            return s
        case .lineBreak:
            return AttributedString("\n")
        case .gloss(let inner):
            // A gloss inside a gloss is flattened by Rust; read it as text.
            return inner.map { piece($0, inGloss: true) }.reduce(AttributedString(), +)
        }
    }

    /// A closed gloss is a tappable `[…]`. An open one shows its text in
    /// brackets like the ONT reader, all of it tappable: when only the two
    /// brackets closed it, each a few points wide, it read as impossible to
    /// close.
    private func gloss(_ inner: [PassageRunFfi], key: GlossKey) -> AttributedString {
        guard let openGlosses else { return glossMark(" […]", link: nil) }
        guard openGlosses.contains(key) else { return glossMark(" […]", link: key.url) }
        var text = inner.map { piece($0, inGloss: true) }.reduce(AttributedString(), +)
        text.link = key.url
        var close = glossMark("\u{00A0}✕", link: key.url)
        close.font = .system(size: glossSize, weight: .bold)
        close.foregroundColor = Color.primary
        return glossMark(" [", link: key.url) + text + close + glossMark("]", link: key.url)
    }

    private func glossMark(_ mark: String, link: URL?) -> AttributedString {
        var s = AttributedString(mark)
        s.font = .system(size: glossSize)
        s.link = link
        s.foregroundColor = Color.secondary
        return s
    }
}
