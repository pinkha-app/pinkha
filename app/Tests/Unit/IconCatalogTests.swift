import Testing
@testable import LeafFeature

@Suite("Icon picker — every emoji and SF Symbol, searchable in French and English")
struct IconCatalogTests {

    @Test func bothCataloguesAreBundledAndFull() {
        let emoji = IconCatalog.emoji.reduce(0) { $0 + $1.items.count }
        let symbols = IconCatalog.symbols.reduce(0) { $0 + $1.items.count }
        #expect(emoji > 1800, "all emoji the system draws, not a hand-picked hundred")
        #expect(symbols > 5000)
        #expect(IconCatalog.emoji.count == 9)
    }

    @Test func aSymbolIsStoredWithItsPrefix() throws {
        let first = try #require(IconCatalog.symbols.first?.items.first)
        #expect(first.isSymbol)
        #expect(first.value == "sf:" + (first.symbolName ?? ""))
    }

    @Test func frenchNamesFindEmoji() {
        let hits = IconCatalog.filter(IconCatalog.emoji, query: "livre").flatMap(\.items).map(\.value)
        #expect(hits.contains("📚"))
        let hearts = IconCatalog.filter(IconCatalog.emoji, query: "COEUR").flatMap(\.items)
        #expect(!hearts.isEmpty, "case, accents and œ are folded")
    }

    @Test func englishKeywordsFindSymbols() {
        let hits = IconCatalog.filter(IconCatalog.symbols, query: "book").flatMap(\.items).map(\.value)
        #expect(hits.contains("sf:book.closed"))
    }

    @Test func everyWordMustMatch() {
        let all = IconCatalog.filter(IconCatalog.emoji, query: "").flatMap(\.items).count
        let narrowed = IconCatalog.filter(IconCatalog.emoji, query: "chat noir").flatMap(\.items).count
        #expect(narrowed > 0 && narrowed < all)
    }
}
