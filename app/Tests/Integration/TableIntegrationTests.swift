import Foundation
import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha
@testable import PinkhaRichText

private func text(_ value: String) -> [InlineTextFfi] {
    value.isEmpty ? [] : [InlineTextFfi(content: value, styles: [])]
}

@MainActor
@Suite("Table — in the editor's view model, on a real library")
struct TableIntegrationTests {

    private func table(_ harness: TypingHarness, at index: Int = 0) throws -> TableFfi {
        let stored = try harness.stored()
        guard case .table(let table) = try #require(stored.indices.contains(index) ? stored[index] : nil).content
        else { throw TestIssue.notATable }
        return table
    }
    private enum TestIssue: Error { case notATable }

    @Test func typingInACellIsSavedAndUndoneAsOneStep() throws {
        let harness = try TypingHarness(type: .table)
        for typed in ["M", "Mi", "Mint"] {
            var changed = TableFfi.blank()
            changed[1, 0] = text(typed)
            harness.vm.saveTable(id: harness.blockId, changed)
        }
        #expect(try table(harness).plainText(row: 1, column: 0) == "Mint")
        harness.vm.undo()
        #expect(try table(harness) == .blank())
        harness.vm.redo()
        #expect(try table(harness).plainText(row: 1, column: 0) == "Mint")
    }

    @Test func aChangeOfShapeKeepsWhatWasJustTypedAndUndoes() throws {
        let harness = try TypingHarness(type: .table)
        var typed = TableFfi.blank()
        typed[0, 0] = text("Plant")
        harness.vm.saveTable(id: harness.blockId, typed)
        harness.vm.endUndoStep()
        let wider = try #require(try typed.edited(.insertColumn(at: 2)))
        harness.vm.convertBlockContent(id: harness.blockId, to: .table(wider))
        #expect(try table(harness) == wider)
        harness.vm.undo()
        #expect(try table(harness) == typed, "the text is still there")
    }

    @Test func aLineTypedBetweenBarsStartsATableAndUndoGivesItBack() throws {
        let harness = try TypingHarness()
        harness.type("| Plant | Height |")
        #expect(harness.vm.startTableFromTypedHeader(id: harness.blockId))
        let started = try table(harness)
        #expect(started.plainText(row: 0, column: 1) == "Height")
        #expect(started.rows.count == 2)
        harness.vm.undo()
        #expect(try harness.stored().first?.content == .text(text("| Plant | Height |")))
    }

    @Test func theSlashCommandKeepsTheTextOfTheLine() throws {
        let harness = try TypingHarness(text: "Garden ")
        harness.type("/tableau\n", at: 7)
        let stored = try harness.stored()
        #expect(stored.count == 2)
        #expect(stored[0].content == .text(text("Garden")))
        #expect(try table(harness, at: 1) == .blank())
    }

    @Test func aPastedMarkdownTableTakesTheEmptyLineAndUndoes() throws {
        let harness = try TypingHarness()
        #expect(harness.vm.pasteBlocks("| a | b |\n|---|--:|\n| 1 | 2 |", at: harness.blockId))
        #expect(try harness.stored().count == 1)
        #expect(try table(harness).alignments == [.natural, .right])
        harness.vm.undo()
        #expect(try harness.stored().map(\.content) == [.text([])])
    }

    @Test func pastedProseIsLeftToTheTextView() throws {
        let harness = try TypingHarness(text: "x")
        #expect(!harness.vm.pasteBlocks("two\nlines", at: harness.blockId))
        #expect(try harness.stored().map(\.content) == [.text(text("x"))])
        #expect(harness.vm.errorMessage == nil)
    }

    @Test func aCopiedTablePastesBackAsItself() throws {
        let harness = try TypingHarness()
        var original = TableFfi.blank()
        original[0, 0] = text("a|b")
        original[1, 1] = [InlineTextFfi(content: "x", styles: [.code])]
        #expect(harness.vm.pasteBlocks(try BlockContentFfi.table(original).markdown(), at: harness.blockId))
        #expect(try table(harness) == original)
    }
}
