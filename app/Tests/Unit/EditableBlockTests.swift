import Testing
import Foundation
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

@Suite("EditableBlock — in-memory editing model")
struct EditableBlockTests {

    @Test func plainTextConcatenatesAllSpans() {
        let block = EditableBlock(
            id: "x",
            content: .text([]),
            spans: [
                InlineTextFfi(content: "Bon", styles: []),
                InlineTextFfi(content: "jour", styles: [.bold])
            ],
            done: false
        )
        #expect(block.plainText == "Bonjour")
    }

    @Test func plainTextEmptyWhenNoSpans() {
        let block = EditableBlock(id: "x", content: .divider, spans: [], done: false)
        #expect(block.plainText == "")
    }

    @Test func idIsStable() {
        let block = EditableBlock(id: "abc", content: .text([]), spans: [], done: false)
        #expect(block.id == "abc")
    }
}

@Suite("BlockCallbacks — closure bundle")
struct BlockCallbacksTests {

    @Test func canBeConstructedWithMinimalCallbacks() {
        let cb = BlockCallbacks(
            onSave: {},
            onSaveSpans: { _ in },
            onDelete: {},
            onNewBlock: { _ in }
        )
        // Optional callbacks are nil by default.
        #expect(cb.onMerge == nil)
        #expect(cb.onNavigatePrevious == nil)
        #expect(cb.onNavigateNext == nil)
        #expect(cb.onStopNavigationRepeat == nil)
        #expect(cb.onFocus == nil)
    }

    @Test func storesAllProvidedCallbacks() {
        var saveCalled = false
        let cb = BlockCallbacks(
            onSave: { saveCalled = true },
            onSaveSpans: { _ in },
            onDelete: {},
            onNewBlock: { _ in }
        )
        cb.onSave()
        #expect(saveCalled)
    }
}

@Suite("NewBlockType — all variants")
struct NewBlockTypeTests {

    @Test func allCasesHaveDisplayName() {
        for type in NewBlockType.allCases {
            #expect(!type.rawValue.isEmpty)
        }
    }

    @Test func idEqualsRawValue() {
        for type in NewBlockType.allCases {
            #expect(type.id == type.rawValue)
        }
    }

    @Test func enumHasExpectedCount() {
        // text, title1 to title6, quote, callout, todo, bulleted,
        // numbered, code, formula, diagram, comment, table, footnote, titled callout, divider, leaf, image, pdf, verse = 24
        #expect(NewBlockType.allCases.count == 24)
        // An image needs a file and a verse a passage, and a divider would
        // drop the text: never offered as a conversion target.
        #expect(NewBlockType.convertible.count == 13)
        #expect(!NewBlockType.convertible.contains(.divider))
        #expect(!NewBlockType.convertible.contains(.table))
        #expect(!NewBlockType.convertible.contains(.leaf))
        #expect(!NewBlockType.convertible.contains(.image))
        #expect(!NewBlockType.convertible.contains(.verse))
    }
}

@Suite("Convert to embed — only a block that is one link")
struct ExtractEmbedURLTests {
    private let site = InlineStyleFfi.link("https://example.com/a")

    private func url(of spans: [InlineTextFfi], as content: BlockContentFfi = .text([])) -> String? {
        extractEmbedURL(from: EditableBlock(id: "b", content: content, spans: spans, done: false))
    }

    @Test func aLinkThatIsTheWholeBlockCanBecomeACard() {
        #expect(url(of: [InlineTextFfi(content: "An article", styles: [site])]) == "https://example.com/a")
        #expect(url(of: [InlineTextFfi(content: "An ", styles: [site]),
                         InlineTextFfi(content: "article", styles: [.bold, site]),
                         InlineTextFfi(content: " ", styles: [])]) == "https://example.com/a")
        #expect(url(of: [InlineTextFfi(content: " https://example.com/b ", styles: [])]) == "https://example.com/b")
    }

    @Test func anAddressQuotedAsCodeIsNotALink() {
        #expect(url(of: [InlineTextFfi(content: "https://example.com/b", styles: [.code])]) == nil)
        #expect(url(of: [InlineTextFfi(content: "https://example.com/b", styles: [])],
                    as: .code(language: "", text: "https://example.com/b")) == nil)
    }

    /// The card used to replace the whole block, sentence or picture included.
    @Test func nothingElseIsSwallowed() {
        #expect(url(of: [InlineTextFfi(content: "Read ", styles: []),
                         InlineTextFfi(content: "this", styles: [site])]) == nil)
        #expect(url(of: [InlineTextFfi(content: "one", styles: [site]),
                         InlineTextFfi(content: "two", styles: [.link("https://example.com/c")])]) == nil)
        #expect(url(of: [InlineTextFfi(content: "Source", styles: [site])],
                    as: .image(file: "p.jpg", caption: [], width: .full)) == nil)
        #expect(url(of: [InlineTextFfi(content: "A leaf", styles: [.link("pinkha://leaf/1")])]) == nil)
        #expect(url(of: []) == nil)
    }

    @Test func aPlaceInALeafCanBeShown() {
        let leaf = "pinkha://leaf/6f9619ff-8b86-4011-b42d-00c04fc964ff"
        #expect(url(of: [InlineTextFfi(content: "Bread > Dough", styles: [.link(leaf + "#Dough")])]) == leaf + "#Dough")
        #expect(url(of: [InlineTextFfi(content: "Bread", styles: [.link(leaf)])]) == nil)
    }
}
