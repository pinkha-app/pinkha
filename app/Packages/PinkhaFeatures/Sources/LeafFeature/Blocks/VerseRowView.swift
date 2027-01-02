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
/// the passage — which opens there in the app, or presents the app to whoever
/// does not have it.
struct VerseRowView: View {
    let reference: String
    let passage: VersePassageFfi?

    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Glosses the reader opened, by position (`verse.gloss`).
    @Binding var openGlosses: Set<GlossKey>
    /// Asked for in the block's menu.
    @Binding var isChangingPassage: Bool
    let onChange: ((BlockContentFfi) -> Void)?

    @State private var showsAppCard = false

    private var typesetter: VerseTypesetter {
        VerseTypesetter(
            bodyFont: typography.resolvedFont(
                theme: theme,
                size: UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale),
            accent: settings.verseAccentColor,
            openGlosses: openGlosses)
    }

    static let glossAnimation = Animation.snappy(duration: 0.25)

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let passage {
                ForEach(passage.verses, id: \.n) { verse in
                    Text(typesetter.attributed(verse))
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
        .sheet(isPresented: $isChangingPassage) {
            if let api = store.api {
                VerseInsertionSheet(api: api, replacing: .init(reference: reference, passage: passage)) { content in
                    openGlosses.removeAll()
                    onChange?(content)
                }
                .presentationDetents([.large])
            }
        }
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
            if let webURL { OntBible.open(webURL) { showsAppCard = true } }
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
        .sheet(isPresented: $showsAppCard) {
            if let webURL { OntBibleCard(passage: webURL) }
        }
        .accessibilityLabel(Text("Open \(passage?.label ?? reference) in La Bible ONT"))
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
