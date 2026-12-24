import Foundation
import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha
@testable import PinkhaRichText

private func span(_ text: String, _ styles: InlineStyleFfi...) -> InlineTextFfi {
    InlineTextFfi(content: text, styles: styles)
}

@MainActor
@Suite("Markdown structure — in the editor, on a real library")
struct MarkdownStructureIntegrationTests {

    @Test func aListStartIsSavedAndUndone() throws {
        let harness = try TypingHarness(text: "a", type: .numbered)
        harness.vm.setListStart(id: harness.blockId, 5)
        #expect(try harness.stored().first?.listStart == 5)
        #expect(harness.vm.numberedListOrdinal(of: try harness.block()) == 5)
        harness.vm.load()
        #expect(try harness.block().listStart == 5, "it is read back")
        harness.vm.endUndoStep()
        harness.vm.setListStart(id: harness.blockId, nil)
        #expect(try harness.stored().first?.listStart == nil)
        harness.vm.undo()
        #expect(try harness.stored().first?.listStart == 5)
    }

    @Test func aDeletedItemComesBackWithTheStartOfItsList() throws {
        let harness = try TypingHarness(text: "a", type: .numbered)
        harness.vm.setListStart(id: harness.blockId, 7)
        harness.vm.endUndoStep()
        harness.vm.deleteBlock(id: harness.blockId)
        harness.vm.undo()
        #expect(try harness.stored().first?.listStart == 7)
    }

    @Test func aListPastedInAQuoteIsReadAsItIs() throws {
        let harness = try TypingHarness()
        #expect(harness.vm.pasteBlocks("> - a\n>   - b\n>\n> 5. c", at: harness.blockId))
        let quote = try #require(try harness.stored().first)
        #expect(quote.content == .quote(icon: "", text: []))
        #expect(quote.children.map(\.content) == [.bulletedListItem([span("a")]), .numberedListItem([span("c")])])
        #expect(quote.children[0].children.map(\.content) == [.bulletedListItem([span("b")])])
        #expect(quote.children[1].listStart == 5)
    }

    @Test func aTypedLinkAndAPictureBecomeWhatTheySay() throws {
        let harness = try TypingHarness()
        harness.type("see [Craft](https://craft.do) now")
        #expect(try harness.block().spans == [span("see "), span("Craft", .link("https://craft.do")), span(" now")])
        harness.vm.undo()
        let picture = try TypingHarness()
        picture.type("a ![cat](https://e.org/c.png)!")
        #expect(try picture.stored().first?.content
                == .text([span("a "), span("cat", .image("https://e.org/c.png")), span("!")]))
    }

    @Test func undoGivesTheTypedLinkBack() throws {
        let harness = try TypingHarness()
        harness.type("[a](https://b.co)")
        harness.vm.undo()
        #expect(try harness.block().spans == [span("[a](https://b.co)")])
    }
}
