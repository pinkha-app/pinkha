import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore

// ── Verse block (ONT Bible) ──────────────────────────────────────────────────

/// Verses of the ONT Bible, set like the ONT reader: verse numbers raised,
/// Hebrew after its transliteration in parentheses, untranslated words in
/// the accent colour. Glosses stay closed as `[…]` and open in place on
/// tap, so a quotation does not weigh a note down.
///
/// Every block ends with where the text comes from — « La Bible ONT » and
/// the passage — as a link to it on ontbible.com.
struct VerseRowView: View {
    let reference: String
    let passage: VersePassageFfi?

    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @Environment(\.openURL) private var openURL

    /// Glosses the reader opened, by position (`verse.gloss`).
    @State private var openGlosses: Set<GlossKey> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let passage {
                ForEach(passage.verses, id: \.n) { verse in
                    Text(attributed(verse))
                        .tint(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
            } else {
                Text("The text of this passage has not been loaded yet.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            source
        }
        .padding(.leading, 12)
        .overlay(alignment: .leading) {
            RoundedRectangle(cornerRadius: 1.5)
                .fill(settings.accentColor.opacity(0.6))
                .frame(width: 3)
        }
        .padding(.vertical, 4)
        .environment(\.openURL, OpenURLAction { url in
            guard let key = GlossKey(url: url) else { return .systemAction }
            if openGlosses.contains(key) { openGlosses.remove(key) } else { openGlosses.insert(key) }
            return .handled
        })
        .accessibilityElement(children: .combine)
    }

    // ── Source line ──────────────────────────────────────────────────────

    private var webURL: URL? {
        guard let api = store.api, let link = try? api.ontVerseWebUrl(reference: reference) else { return nil }
        return URL(string: link)
    }

    private var source: some View {
        Button {
            if let webURL { openURL(webURL) }
        } label: {
            HStack(spacing: 4) {
                Text(verbatim: "— \(passage?.label ?? reference) · La Bible ONT")
                Image(systemName: "arrow.up.right")
                    .imageScale(.small)
                    .accessibilityHidden(true)
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
        .buttonStyle(.plain)
        .disabled(webURL == nil)
        .accessibilityLabel(Text("Open \(passage?.label ?? reference) in La Bible ONT"))
    }

    // ── Composition ──────────────────────────────────────────────────────

    private var bodySize: CGFloat {
        UIFont.preferredFont(forTextStyle: .body).pointSize * fontScale
    }

    private var bodyFont: Font {
        Font(typography.resolvedFont(theme: theme, size: bodySize))
    }

    private func attributed(_ verse: PassageVerseFfi) -> AttributedString {
        var out = AttributedString()
        var number = AttributedString("\(verse.n)\u{00A0}")
        number.font = .system(size: bodySize * 0.62)
        number.baselineOffset = bodySize * 0.33
        number.foregroundColor = settings.accentColor
        out += number

        var glossIndex = 0
        for run in verse.runs {
            if case .gloss(let inner) = run {
                out += gloss(inner, key: GlossKey(verse: verse.n, index: glossIndex))
                glossIndex += 1
            } else {
                out += piece(run, secondary: false)
            }
        }
        return out
    }

    private func piece(_ run: PassageRunFfi, secondary: Bool) -> AttributedString {
        switch run {
        case .text(let text, let italic, let strong, let tone):
            var s = AttributedString(text)
            s.font = bodyFont
            var intent: InlinePresentationIntent = []
            if italic { intent.insert(.emphasized) }
            if strong || tone == .term || tone == .name { intent.insert(.stronglyEmphasized) }
            if !intent.isEmpty { s.inlinePresentationIntent = intent }
            switch tone {
            case .term:           s.foregroundColor = settings.accentColor
            case .name:           s.foregroundColor = Color.orange
            case .crossReference:
                s.foregroundColor = Color.secondary
                s.underlineStyle = .init(pattern: .dot)
            case .plain:
                if secondary { s.foregroundColor = Color.secondary }
            }
            return s
        case .hebrew(let transliteration, let hebrew):
            // First Strong Isolate … Pop Directional Isolate: the Hebrew runs
            // right to left without dragging the French punctuation after it
            // to the wrong side — the web reader's `dir="rtl"`, in Unicode.
            let isolated = "\u{2068}\(hebrew)\u{2069}"
            var s = AttributedString(transliteration.map { "(\($0) / \(isolated))" } ?? isolated)
            s.font = .system(size: bodySize * 0.86)
            s.foregroundColor = Color.secondary
            if let transliteration {
                // Only the transliteration is italic; Hebrew has no italic.
                if let range = s.range(of: transliteration) {
                    s[range].inlinePresentationIntent = .emphasized
                }
            }
            return s
        case .lineBreak:
            return AttributedString("\n")
        case .gloss(let inner):
            // A gloss inside a gloss is flattened by Rust; read it as text.
            return inner.map { piece($0, secondary: true) }.reduce(AttributedString(), +)
        }
    }

    /// A closed gloss is a tappable `[…]`; an open one shows its text, in
    /// brackets like the ONT reader, and closes on the same tap.
    private func gloss(_ inner: [PassageRunFfi], key: GlossKey) -> AttributedString {
        let isOpen = openGlosses.contains(key)
        var open = AttributedString(isOpen ? " [" : " […]")
        open.font = .system(size: bodySize * 0.86)
        open.link = key.url
        open.foregroundColor = Color.secondary
        guard isOpen else { return open }
        var text = inner.map { piece($0, secondary: true) }.reduce(AttributedString(), +)
        text.font = .system(size: bodySize * 0.86)
        var close = AttributedString("]")
        close.font = .system(size: bodySize * 0.86)
        close.link = key.url
        return open + text + close
    }
}

/// Which gloss of which verse, carried by the link the gloss marker opens.
struct GlossKey: Hashable {
    let verse: Int
    let index: Int

    static let scheme = "pinkha-gloss"

    var url: URL? { URL(string: "\(Self.scheme)://\(verse)/\(index)") }

    init(verse: Int, index: Int) { self.verse = verse; self.index = index }

    init?(url: URL) {
        guard url.scheme == Self.scheme, let host = url.host(), let verse = Int(host),
              let index = Int(url.lastPathComponent) else { return nil }
        self.init(verse: verse, index: index)
    }
}
