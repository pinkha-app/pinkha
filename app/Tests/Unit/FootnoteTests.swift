import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature
@testable import PinkhaRichText
@testable import Pinkha

@Suite("Footnote marks — typed, drawn, tapped")
struct FootnoteTests {
    private let font = UIFont.systemFont(ofSize: 17)

    @Test func theClosingBracketMakesAMark() {
        let typed = typedFootnoteMark(previous: "a[^12", current: "a[^12]", caret: 6)
        #expect(typed?.label == "12")
        #expect(typed?.whole == NSRange(location: 1, length: 5))
        #expect(typedFootnoteMark(previous: "[x", current: "[x]", caret: 3) == nil)
        #expect(typedFootnoteMark(previous: "[^a b", current: "[^a b]", caret: 6) == nil)
        #expect(typedFootnoteMark(previous: "[^", current: "[^]", caret: 3) == nil)
    }

    @Test func aMarkRoundTripsAndLeadsToItsNote() throws {
        let spans = [InlineTextFfi(content: "text", styles: []),
                     InlineTextFfi(content: "note é", styles: [.footnote("note é")])]
        let shown = spansToAttributed(spans, police: font)
        #expect(attributedToSpans(shown, police: font) == spans)
        let url = try #require(shown.attribute(.link, at: 4, effectiveRange: nil) as? URL)
        #expect(FootnoteLink.label(of: url) == "note é")
        #expect(FootnoteLink.label(of: try #require(URL(string: "pinkha://leaf/1"))) == nil)
    }

    @Test func aMarkIsPutAtTheCaretWithoutLosingAStyle() {
        let text = [InlineTextFfi(content: "ab", styles: [.bold]), InlineTextFfi(content: "c", styles: [])]
        let mark = InlineTextFfi(content: "1", styles: [.footnote("1")])
        #expect(text.inserting(mark, at: 1) == [
            InlineTextFfi(content: "a", styles: [.bold]), mark,
            InlineTextFfi(content: "b", styles: [.bold]), InlineTextFfi(content: "c", styles: []),
        ])
        #expect(text.inserting(mark, at: 2) == [text[0], mark, text[1]])
        #expect(text.inserting(mark, at: nil) == text + [mark])
        #expect([InlineTextFfi]().inserting(mark, at: 0) == [mark])
    }
}
