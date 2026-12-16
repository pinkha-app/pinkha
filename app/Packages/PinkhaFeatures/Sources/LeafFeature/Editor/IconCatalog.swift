import Foundation
import PinkhaCore

// ── Icon catalogue ────────────────────────────────────────────────────────────

/// Every icon the picker offers: all emoji the system draws, and the
/// SF Symbols available from the deployment target. Both lists are generated
/// at build time by `utilities/scripts/icon-catalog/` (Unicode emoji-test,
/// CLDR French names, CoreGlyphs metadata) and bundled as JSON.
///
/// An icon is stored as a `String`: the emoji itself, or `sf:<symbol name>`.
public enum IconCatalog {
    /// The one definition lives with the renderer (`IconKind`, PinkhaCore).
    public static let symbolPrefix = IconKind.symbolPrefix

    public struct Item: Identifiable, Hashable, Sendable {
        /// What gets stored: the emoji, or `sf:<name>`.
        public let value: String
        /// Folded name and keywords, French and English, for search.
        let searchText: String
        public var id: String { value }
        public var isSymbol: Bool { value.hasPrefix(IconCatalog.symbolPrefix) }
        public var symbolName: String? {
            isSymbol ? String(value.dropFirst(IconCatalog.symbolPrefix.count)) : nil
        }
    }

    public struct Section: Identifiable, Sendable {
        /// English group / category key; its label goes through
        /// Localizable.xcstrings.
        public let key: String
        public let items: [Item]
        public var id: String { key }
    }

    public static let emoji: [Section] = load("emoji") { (raw: [EmojiGroup]) in
        raw.map { group in
            Section(key: group.name, items: group.emojis.map { e in
                Item(value: e.e, searchText: fold(([e.en, e.fr] + (e.k ?? [])).joined(separator: " ")))
            })
        }
    }

    public static let symbols: [Section] = load("sf-symbols") { (raw: [SymbolCategory]) in
        raw.map { category in
            Section(key: category.key, items: category.symbols.map { s in
                Item(value: symbolPrefix + s.n,
                     searchText: fold(([s.n.replacingOccurrences(of: ".", with: " ")] + (s.k ?? []))
                        .joined(separator: " ")))
            })
        }
    }

    /// Sections reduced to the items whose name or keywords contain every
    /// word of `query` — accents, case and apostrophes ignored.
    public static func filter(_ sections: [Section], query: String) -> [Section] {
        let words = fold(query).split(separator: " ").map(String.init)
        guard !words.isEmpty else { return sections }
        return sections.compactMap { section in
            let items = section.items.filter { item in words.allSatisfy { item.searchText.contains($0) } }
            return items.isEmpty ? nil : Section(key: section.key, items: items)
        }
    }

    /// Lowercase, no diacritics, no apostrophes — the same idea as the
    /// library search (`text_fold.rs`), for these short labels.
    static func fold(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
            .replacingOccurrences(of: "’", with: "")
            .replacingOccurrences(of: "'", with: "")
            .replacingOccurrences(of: "œ", with: "oe")
    }

    // MARK: Bundled JSON

    private struct EmojiGroup: Decodable {
        let name: String
        let emojis: [EmojiEntry]
    }
    private struct EmojiEntry: Decodable {
        let e: String
        let en: String
        let fr: String
        let k: [String]?
    }
    private struct SymbolCategory: Decodable {
        let key: String
        let symbols: [SymbolEntry]
    }
    private struct SymbolEntry: Decodable {
        let n: String
        let k: [String]?
    }

    private static func load<Raw: Decodable>(_ name: String,
                                             _ build: (Raw) -> [Section]) -> [Section] {
        guard let url = Bundle.module.url(forResource: name, withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let raw = try? JSONDecoder().decode(Raw.self, from: data)
        else { return [] }
        return build(raw)
    }
}
