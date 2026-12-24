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
@Suite("Footnotes — a mark in the text, a note at the end")
struct FootnoteIntegrationTests {

    @Test func theSlashCommandMarksTheCaretAndOpensANote() throws {
        let harness = try TypingHarness(text: "Before after")
        harness.type("/footnote\n", at: 7)
        let stored = try harness.stored()
        #expect(stored.count == 2)
        #expect(stored[0].content.spansOrEmpty.map(\.footnoteLabel).contains("1"))
        #expect(stored[0].content.plainText.hasSuffix("after"), "the text around it is kept")
        #expect(stored[1].content == .footnote(label: "1", text: []))
        #expect(harness.vm.autoFocusId == stored[1].id, "writing goes on in the note")
    }

    @Test func eachNoteTakesTheNextFreeNumber() throws {
        let harness = try TypingHarness(text: "a")
        harness.vm.addFootnote(in: harness.blockId)
        harness.vm.addFootnote(in: harness.blockId)
        #expect(try harness.stored().map(\.content) == [
            .text([span("a"), span("1", .footnote("1")), span("2", .footnote("2"))]),
            .footnote(label: "1", text: []), .footnote(label: "2", text: []),
        ])
    }

    @Test func undoRemovesTheMarkAndTheNoteTogether() throws {
        let harness = try TypingHarness(text: "a")
        harness.vm.addFootnote(in: harness.blockId)
        harness.vm.undo()
        #expect(try harness.stored().map(\.content) == [.text([span("a")])])
    }

    @Test func theMarkFindsItsNoteAndTheNoteItsMark() throws {
        let harness = try TypingHarness(text: "a")
        harness.vm.addFootnote(in: harness.blockId)
        #expect(harness.vm.note(for: "1")?.id == harness.vm.blocks.last?.id)
        #expect(harness.vm.firstMark(of: "1")?.id == harness.blockId)
        #expect(harness.vm.note(for: "9") == nil)
    }

    @Test func aTypedMarkAddsTheNoteOnce() throws {
        let harness = try TypingHarness(text: "a")
        harness.vm.addNoteIfMissing(for: "source")
        harness.vm.addNoteIfMissing(for: "Source")
        #expect(try harness.stored().map(\.content) == [.text([span("a")]), .footnote(label: "source", text: [])])
    }

    @Test func pastedFootnotesAreMarksAndNotes() throws {
        let harness = try TypingHarness()
        #expect(harness.vm.pasteBlocks("One[^a].\n\n[^a]: The note.", at: harness.blockId))
        #expect(try harness.stored().map(\.content) == [
            .text([span("One"), span("a", .footnote("a")), span(".")]),
            .footnote(label: "a", text: [span("The note.")]),
        ])
    }
}
