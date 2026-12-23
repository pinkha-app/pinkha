import Testing
import Foundation
import PinkhaFFI
@testable import LeafFeature

/// The JSON Rust writes for a verse block, as `serde` shapes it.
private let rustVerseJSON = """
{"Verse":{"reference":"bereshit/bereshit-1?v=1-2","passage":{
  "book_title":"Bereshit","book_french":"Genèse","unit_number":1,"fingerprint":"ca2599f9c13c",
  "verses":[
    {"n":1,"runs":[
      {"kind":"Text","text":"Quand ","italic":false,"strong":false,"tone":"Plain"},
      {"kind":"Hebrew","transliteration":"bereshit","hebrew":"בְּרֵאשִׁית"},
      {"kind":"Gloss","runs":[{"kind":"Text","text":"sans article","italic":false,"strong":true,"tone":"Plain"}]},
      {"kind":"Text","text":"ʾElohim","italic":false,"strong":false,"tone":"Term"}
    ]},
    {"n":2,"runs":[{"kind":"Hebrew","hebrew":"ראשׁ"},{"kind":"LineBreak"}]}
  ]}}}
"""

@Suite("Verse blocks — the Swift mirror of Rust's model")
struct VerseBlockTests {

    private func decode(_ json: String) throws -> BlockContentFfi {
        try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8))
    }

    @Test func rustsVerseBlockDecodesAndRoundTrips() throws {
        let content = try decode(rustVerseJSON)
        guard case .verse(let reference, let passage) = content, let passage else {
            Issue.record("not a verse with text: \(content)"); return
        }
        #expect(reference == "bereshit/bereshit-1?v=1-2")
        #expect(passage.verses.count == 2)
        #expect(passage.verses[0].runs[1] == .hebrew(transliteration: "bereshit", hebrew: "בְּרֵאשִׁית"))
        #expect(passage.verses[1].runs[0] == .hebrew(transliteration: nil, hebrew: "ראשׁ"))
        if case .gloss(let inner) = passage.verses[0].runs[2] {
            #expect(inner == [.text("sans article", italic: false, strong: true, tone: .plain)])
        } else { Issue.record("the gloss was lost") }

        let again = try decode(String(decoding: try JSONEncoder().encode(content), as: UTF8.self))
        #expect(again == content)
        #expect(content.isVerse)
        #expect(content.isNavigationTarget, "glosses and link open on a locked leaf too")
    }

    @Test func aBlockWithoutTextYetDecodes() throws {
        let content = try decode(#"{"Verse":{"reference":"chanokh/chanokh-1?v=3"}}"#)
        #expect(content == .verse(reference: "chanokh/chanokh-1?v=3", passage: nil))
    }

    @Test func whatALaterVersionAddsReadsAsPlainText() throws {
        let content = try decode("""
        {"Verse":{"reference":"x/x-1","passage":{"book_title":"X","unit_number":1,"fingerprint":"f",
          "verses":[{"n":1,"runs":[
            {"kind":"Footnote","text":"kept"},
            {"kind":"Text","text":"toned","tone":"Angel"}
          ]}]}}}
        """)
        guard case .verse(_, let passage?) = content else { Issue.record("no passage"); return }
        #expect(passage.verses[0].runs == [
            .text("kept", italic: false, strong: false, tone: .plain),
            .text("toned", italic: false, strong: false, tone: .plain),
        ])
        #expect(passage.bookFrench == nil)
    }

    @Test func theLabelMatchesTheOntSite() {
        let verse = { (n: Int) in PassageVerseFfi(n: n, runs: []) }
        let passage = { (ns: [Int]) in
            VersePassageFfi(bookTitle: "Bereshit", bookFrench: nil, unitNumber: 1,
                            verses: ns.map(verse), fingerprint: "f")
        }
        #expect(passage([1, 2, 3]).label == "Bereshit 1:1-3")
        #expect(passage([7]).label == "Bereshit 1:7")
        #expect(passage([]).label == "Bereshit 1")
    }

    @Test func aVerseIsInsertedThroughItsSheetNeverConvertedTo() {
        #expect(NewBlockType.allCases.contains(.verse))
        #expect(!NewBlockType.convertible.contains(.verse))
        #expect(blockContent(for: .verse, preserving: []) == .text([]))
    }

    @Test func theGlossesOfAVerseAreCountedInReadingOrder() {
        let text = PassageRunFfi.text("a", italic: false, strong: false, tone: .plain)
        let verse = PassageVerseFfi(n: 4, runs: [text, .gloss([text]), text, .gloss([text])])
        #expect(GlossKey.all(in: verse) == [GlossKey(verse: 4, index: 0), GlossKey(verse: 4, index: 1)])
        #expect(GlossKey.all(in: PassageVerseFfi(n: 5, runs: [text])).isEmpty)
    }

    @Test func aGlossMarkerCarriesItsVerseAndPosition() throws {
        let key = GlossKey(verse: 12, index: 3)
        let url = try #require(key.url)
        #expect(GlossKey(url: url) == key)
        #expect(GlossKey(url: try #require(URL(string: "https://ontbible.com/fr/lire/x"))) == nil)
    }
}
