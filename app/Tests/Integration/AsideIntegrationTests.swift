import Testing
import PinkhaFFI
import PinkhaRichText
@testable import LeafFeature
@testable import Pinkha

@MainActor
@Suite("Comments, notes and states — typed, stored, undone")
struct AsideIntegrationTests {
    private func run(_ text: String, _ styles: InlineStyleFfi...) -> InlineTextFfi {
        InlineTextFfi(content: text, styles: styles)
    }

    @Test func whatIsTypedIsStoredAndWritingGoesOnOutside() throws {
        let harness = try TypingHarness()
        harness.type("a %%b%% c^[d] e")
        harness.vm.flushAllBursts()
        #expect(try harness.stored()[0].content == .text([
            run("a "), run("b", .comment), run(" c"), run("d", .note), run(" e")]))
    }

    @Test func returnAfterTheSignStartsAComment() throws {
        let harness = try TypingHarness(text: "%%")
        #expect(harness.vm.startCommentFromTypedMark(id: harness.blockId))
        harness.vm.saveBlock(id: harness.blockId, spans: [run("one\n\ntwo")])
        harness.vm.flushAllBursts()
        #expect(try harness.stored()[0].content == .comment(text: "one\n\ntwo"))
        harness.vm.undo()
        harness.vm.undo()
        #expect(harness.vm.blocks[0].content == .text([]) || harness.vm.blocks[0].plainText == "%%")
    }

    @Test func aCommentTurnedIntoTextStaysAComment() throws {
        let harness = try TypingHarness(text: "x")
        harness.vm.convertBlockContent(id: harness.blockId, to: .comment(text: "secret"))
        harness.vm.editBlocks([harness.blockId], .changeKind(kind: .quote))
        #expect(try harness.stored()[0].content == .quote(icon: "", text: [run("secret", .comment)]))
    }

    @Test func aTaskGoesThroughItsStatesAndBack() throws {
        let harness = try TypingHarness(text: "Water", type: .todo)
        let (vm, id) = (harness.vm, harness.blockId)
        vm.setTaskState(id: id, "/")
        #expect(try harness.stored()[0].taskMark == "/")
        vm.startNewUndoStep()
        vm.setTaskState(id: id, "-")
        #expect(try harness.stored()[0].content == .todo(done: true, text: [run("Water")]))
        vm.undo()
        #expect(vm.blocks[0].taskState == "/")
        #expect(try harness.stored()[0].taskMark == "/")
        vm.toggleBlockDone(id: id)
        #expect(try harness.stored()[0].taskMark == nil)
        #expect(vm.blocks[0].done)
    }

    @Test func undoingAConversionGivesTheMarkBack() throws {
        let harness = try TypingHarness(text: "Water", type: .todo)
        harness.vm.setTaskState(id: harness.blockId, "?")
        harness.vm.startNewUndoStep()
        harness.vm.convertBlockContent(id: harness.blockId, to: .text([run("Water")]))
        #expect(try harness.stored()[0].taskMark == nil)
        harness.vm.undo()
        #expect(try harness.stored()[0].taskMark == "?")
    }

    @Test func writingInATaskKeepsItsMark() throws {
        let harness = try TypingHarness(text: "Water", type: .todo)
        harness.vm.setTaskState(id: harness.blockId, "/")
        harness.vm.saveBlock(id: harness.blockId, spans: [run("Water the roses")])
        harness.vm.flushAllBursts()
        #expect(try harness.stored()[0].taskMark == "/")
    }
}
