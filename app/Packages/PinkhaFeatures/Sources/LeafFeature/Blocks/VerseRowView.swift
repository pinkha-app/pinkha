import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore

// ── Verse block (ONT Bible) ──────────────────────────────────────────────────

/// Verses of the ONT Bible, set like the ONT reader: verse numbers raised,
/// Hebrew after its transliteration in parentheses, untranslated words in
/// the accent colour. Glosses stay closed as `[…]` and open in place on
/// tap, so a quotation does not weigh a note down; a tap anywhere on an open
/// gloss, or on the ✕ that ends it, closes it.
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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Glosses the reader opened, by position (`verse.gloss`).
    @Binding var openGlosses: Set<GlossKey>

    static let glossAnimation = Animation.snappy(duration: 0.25)

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let passage {
                ForEach(passage.verses, id: \.n) { verse in
                    Text(attributed(verse))
                        .tint(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                        .accessibilityValue(glossState(of: verse) ?? Text(verbatim: ""))
                        .accessibilityActions { glossActions(for: verse) }
                }
            } else {
                Text("The text of this passage has not been loaded yet.")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            }
            source
        }
        .padding(.leading, 12)
        .overlay(alignment: .leading) {
            RoundedRectangle(cornerRadius: 1.5)
                .fill(settings.verseAccentColor.opacity(0.6))
                .frame(width: 3)
        }
        .padding(.vertical, 4)
        .environment(\.openURL, OpenURLAction { url in
            guard let key = GlossKey(url: url) else { return .systemAction }
            withAnimation(reduceMotion ? nil : Self.glossAnimation) {
                openGlosses.formSymmetricDifference([key])
            }
            return .handled
        })
        // One stop per verse: each says whether its comments are open.
        .accessibilityElement(children: .contain)
    }

    // ── VoiceOver ────────────────────────────────────────────────────────

    /// SwiftUI has no expanded/collapsed trait, so the state is the value.
    private func glossState(of verse: PassageVerseFfi) -> Text? {
        let keys = GlossKey.all(in: verse)
        guard !keys.isEmpty else { return nil }
        let open = openGlosses.intersection(keys).count
        if open == 0 { return Text("Comments collapsed") }
        if open == keys.count { return Text("Comments expanded") }
        return Text("\(open) of \(keys.count) comments expanded")
    }

    @ViewBuilder
    private func glossActions(for verse: PassageVerseFfi) -> some View {
        let keys = Set(GlossKey.all(in: verse))
        if !keys.isSubset(of: openGlosses) {
            Button("Expand comments") { openGlosses.formUnion(keys) }
        }
        if !keys.isDisjoint(with: openGlosses) {
            Button("Collapse comments") { openGlosses.subtract(keys) }
        }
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
            .font(.pinkha(.footnote))
            .foregroundStyle(.secondary)
        }
        .buttonStyle(.pinkhaPress)
        .disabled(webURL == nil)
        .accessibilityLabel(Text("Open \(passage?.label ?? reference) in La Bible ONT"))
    }

    // ── Composition ──────────────────────────────────────────────────────

    private var bodySize: CGFloat {
        UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
    }

    private var bodyFont: Font {
        Font(typography.resolvedFont(theme: theme, size: bodySize))
    }

    private func attributed(_ verse: PassageVerseFfi) -> AttributedString {
        var out = AttributedString()
        var number = AttributedString("\(verse.n)\u{00A0}")
        number.font = .system(size: bodySize * 0.62)
        number.baselineOffset = bodySize * 0.33
        number.foregroundColor = settings.verseAccentColor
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
            case .term:           s.foregroundColor = settings.verseAccentColor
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

    /// A closed gloss is a tappable `[…]`. An open one shows its text in
    /// brackets like the ONT reader, all of it tappable: when only the two
    /// brackets closed it, each a few points wide, it read as impossible to
    /// close.
    private func gloss(_ inner: [PassageRunFfi], key: GlossKey) -> AttributedString {
        guard openGlosses.contains(key) else { return glossMark(" […]", link: key.url) }
        var text = inner.map { piece($0, secondary: true) }.reduce(AttributedString(), +)
        text.font = .system(size: bodySize * 0.86)
        text.link = key.url
        var close = glossMark("\u{00A0}✕", link: key.url)
        close.font = .system(size: bodySize * 0.86, weight: .bold)
        close.foregroundColor = Color.primary
        return glossMark(" [", link: key.url) + text + close + glossMark("]", link: key.url)
    }

    private func glossMark(_ mark: String, link: URL?) -> AttributedString {
        var s = AttributedString(mark)
        s.font = .system(size: bodySize * 0.86)
        s.link = link
        s.foregroundColor = Color.secondary
        return s
    }
}

/// Which gloss of which verse, carried by the link the gloss marker opens.
struct GlossKey: Hashable {
    let verse: Int
    let index: Int

    static let scheme = "pinkha-gloss"

    var url: URL? { URL(string: "\(Self.scheme)://\(verse)/\(index)") }

    init(verse: Int, index: Int) { self.verse = verse; self.index = index }

    /// The glosses of a verse, in reading order.
    static func all(in verse: PassageVerseFfi) -> [GlossKey] {
        let count = verse.runs.count { if case .gloss = $0 { true } else { false } }
        return (0..<count).map { GlossKey(verse: verse.n, index: $0) }
    }

    init?(url: URL) {
        guard url.scheme == Self.scheme, let host = url.host(), let verse = Int(host),
              let index = Int(url.lastPathComponent) else { return nil }
        self.init(verse: verse, index: index)
    }
}
