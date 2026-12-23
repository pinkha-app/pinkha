import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature
@testable import PinkhaRichText
@testable import Pinkha

private func row(_ content: BlockContentFfi, depth: Int = 0, start: UInt32? = nil) -> EditableBlock {
    EditableBlock(id: UUID().uuidString, content: content, spans: [], done: false, listStart: start, depth: depth)
}

@Suite("Lists that start elsewhere than at 1")
struct ListStartTests {
    private func numbers(_ rows: [EditableBlock]) -> [Int?] {
        rows.indices.map { rows.numberedListOrdinal(at: $0) }
    }

    @Test func aListGoesOnFromItsStart() {
        let item = BlockContentFfi.numberedListItem([])
        #expect(numbers([row(item, start: 5), row(item), row(.text([]), depth: 1), row(item)]) == [5, 6, nil, 7])
        #expect(numbers([row(item), row(item, start: 1), row(item)]) == [1, 1, 2], "two lists that touch")
        #expect(numbers([row(item, start: 0), row(item)]) == [0, 1])
        #expect(numbers([row(item, start: 5), row(.divider), row(item)]) == [5, nil, 1])
    }
}

@Suite("Quotes that hold blocks")
struct EnclosingQuoteTests {
    @Test func everyQuoteARowIsInsideDrawsItsBar() {
        let quote = BlockContentFfi.quote(icon: "", text: [])
        let rows = [row(quote), row(.bulletedListItem([]), depth: 1), row(quote, depth: 2),
                    row(.text([]), depth: 3), row(.text([]))]
        #expect(rows.indices.map { rows.enclosingBars(at: $0).map(\.depth) } == [[], [0], [0], [0, 2], []])
    }
}

@Suite("Links and pictures — typed as Markdown")
struct TypedMarkdownLinkTests {
    private func typed(_ text: String) -> TypedMarkdownLink? {
        typedMarkdownLink(previous: String(text.dropLast()), current: text, caret: (text as NSString).length)
    }

    @Test func theClosingParenthesisCompletesThem() {
        #expect(typed("see [Craft](https://craft.do)") == TypedMarkdownLink(
            whole: NSRange(location: 4, length: 25), label: NSRange(location: 5, length: 5),
            url: "https://craft.do", isImage: false))
        #expect(typed("📕 ![a cat](cat.png)")?.isImage == true)
        #expect(typed("📕 ![a cat](cat.png)")?.label == NSRange(location: 5, length: 5))
    }

    @Test func nothingElseDoes() {
        for text in ["(note)", "[x]()", "[](u)", "[a] (b)", "[a](b c)", "f(x)"] {
            #expect(typed(text) == nil, "\(text)")
        }
        #expect(typedMarkdownLink(previous: "", current: "[a](b)", caret: 6) == nil, "a paste")
    }
}

@Suite("Pictures in the text — attributes")
struct PictureRunTests {
    private let font = UIFont.systemFont(ofSize: 17)

    @Test func theyRoundTripAloneLinkedAndTitled() {
        let spans = [
            InlineTextFfi(content: "a cat", styles: [.image("https://e.org/cat.png"), .title("mine")]),
            InlineTextFfi(content: " and ", styles: []),
            InlineTextFfi(content: "build", styles: [.link("https://e.org"), .image("https://e.org/b.svg")]),
            InlineTextFfi(content: "site", styles: [.link("https://e.org"), .title("home")]),
        ]
        #expect(attributedToSpans(spansToAttributed(spans, police: font), police: font) == spans)
    }

    @Test func aPictureOpensWhenTapped() {
        let shown = spansToAttributed([InlineTextFfi(content: "x", styles: [.image("https://e.org/x.png")])], police: font)
        #expect(shown.attribute(.link, at: 0, effectiveRange: nil) as? URL == URL(string: "https://e.org/x.png"))
    }

    @Test func aPictureOnTheWebIsNotLookedForInTheLibrary() {
        #expect(ImageRowView.webAddress("https://e.org/a.png")?.host() == "e.org")
        #expect(ImageRowView.webAddress("3202ea4c.png") == nil)
        #expect(ImageRowView.webAddress("file:///etc/passwd") == nil)
    }
}
