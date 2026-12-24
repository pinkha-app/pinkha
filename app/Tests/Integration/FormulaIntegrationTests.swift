import Testing
import PinkhaFFI
import PinkhaRichText
@testable import LeafFeature
@testable import Pinkha

@MainActor
@Suite("Formulas — stored, converted, undone")
struct FormulaIntegrationTests {

    @Test func aTypedBlockIsStoredAndUndoGivesTheDollarsBack() throws {
        let harness = try TypingHarness(text: "$")
        let typed = [InlineTextFfi(content: "$$", styles: [])]
        harness.vm.convertWhileTyping(id: harness.blockId, TypedConversion(
            typed: typed, content: .math(tex: ""), caret: 0))
        harness.vm.convertBlockContent(id: harness.blockId, to: .math(tex: "x^2"))
        #expect(try harness.stored()[0].content == .math(tex: "x^2"))
        harness.vm.undo()
        #expect(harness.vm.blocks[0].content == .math(tex: "") || harness.vm.blocks[0].spans == typed)
    }

    @Test func aFormulaTurnedIntoTextStaysAFormula() throws {
        let harness = try TypingHarness(text: "x")
        harness.vm.convertBlockContent(id: harness.blockId, to: .math(tex: "x^2"))
        harness.vm.editBlocks([harness.blockId], .changeKind(kind: .text))
        #expect(try harness.stored()[0].content == .text([InlineTextFfi(content: "x^2", styles: [.math])]))
    }

    @Test func mergingCountsAFormulaAsOneCharacter() throws {
        let harness = try TypingHarness(text: "x")
        let vm = harness.vm
        vm.saveBlock(id: harness.blockId, spans: [InlineTextFfi(content: "a ", styles: []),
                                                  InlineTextFfi(content: "\\frac{1}{2}", styles: [.math])])
        let second = try #require(vm.addBlock(type: .text, afterId: harness.blockId))
        _ = vm.backspaceAtStart(of: second, spans: [InlineTextFfi(content: "b", styles: [])])
        #expect(vm.autoFocusOffset == 3)
    }

    @Test func nothingMergesIntoAFormula() throws {
        let harness = try TypingHarness(text: "x")
        harness.vm.convertBlockContent(id: harness.blockId, to: .math(tex: "x"))
        let second = try #require(harness.vm.addBlock(type: .text, afterId: harness.blockId))
        #expect(harness.vm.backspaceAtStart(of: second, spans: [InlineTextFfi(content: "b", styles: [])]) == .keep)
    }
}
