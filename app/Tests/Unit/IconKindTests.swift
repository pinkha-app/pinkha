import Testing
import UIKit
@testable import PinkhaCore

/// The `sf:` prefix is a contract shared with the icon picker and the Rust
/// Markdown export: every display site relies on this parser to tell an
/// emoji from an SF Symbol.
@Suite("Icon kind")
struct IconKindTests {

    @Test("an emoji stays an emoji")
    func emoji() {
        #expect(IconKind.parse("📕") == .emoji("📕"))
        #expect(IconKind.parse("🗂️") == .emoji("🗂️"))
    }

    @Test("the sf: prefix names a symbol")
    func symbol() {
        #expect(IconKind.parse("sf:book.closed.fill") == .symbol("book.closed.fill"))
    }

    @Test("Pinkha's own icons are a kind apart, and look like symbols to everyone else", arguments: OwnIcon.allCases)
    func own(icon: OwnIcon) {
        #expect(IconKind.parse(icon.stored) == .own(icon))
        #expect(icon.stored.hasPrefix(IconKind.symbolPrefix))
        #expect(UIImage(named: icon.assetName) != nil)
    }

    @Test("what is stored never changes: the files of a vault hold it")
    func ownAsStored() {
        #expect(OwnIcon.allCases.map(\.stored) == ["sf:pinkha.pot", "sf:pinkha.bible"])
    }

    @Test("nil, empty and blank mean no icon")
    func none() {
        #expect(IconKind.parse(nil) == .none)
        #expect(IconKind.parse("") == .none)
        #expect(IconKind.parse("  ") == .none)
    }

    @Test("the prefix is case-sensitive, like the Rust side")
    func prefixIsExact() {
        #expect(IconKind.parse("SF:book") == .emoji("SF:book"))
    }

    @Test("a stored symbol parses back to its name")
    func storedValueRoundTrips() {
        let stored = IconKind.storedValue(forSymbol: "star.fill")
        #expect(stored == "sf:star.fill")
        #expect(IconKind.parse(stored) == .symbol("star.fill"))
    }

    @Test("an unknown or empty symbol name falls back to a neutral page")
    func fallbackRule() {
        #expect(IconKind.resolvedSymbolName("star.fill") { _ in true } == "star.fill")
        #expect(IconKind.resolvedSymbolName("from.a.newer.os") { _ in false } == IconKind.fallbackSymbol)
        #expect(IconKind.resolvedSymbolName("") { _ in true } == IconKind.fallbackSymbol)
    }

    @Test("on this OS, a real symbol resolves to itself and a bogus one to the fallback")
    func fallbackAgainstTheSystem() {
        #expect(IconKind.resolvedSymbolName("book.closed.fill") == "book.closed.fill")
        #expect(IconKind.resolvedSymbolName("not.a.real.symbol.pinkha") == IconKind.fallbackSymbol)
        // The fallback itself must exist, or the "never an empty gap" promise breaks.
        #expect(UIImage(systemName: IconKind.fallbackSymbol) != nil)
        #expect(IconKind.symbolImage(named: "not.a.real.symbol.pinkha") != nil)
    }
}
