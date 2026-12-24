import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

@MainActor
@Suite("Callouts — written, folded, undone")
struct CalloutIntegrationTests {

    @Test func writingGoesOnInsideIt() throws {
        let harness = try TypingHarness(text: "Title")
        harness.vm.convertBlockContent(id: harness.blockId, to: .callout(
            kind: "warning", title: harness.vm.blocks[0].spans, fold: .closed))
        harness.vm.addBlock(type: .text, afterId: harness.blockId)
        #expect(harness.vm.blocks.map(\.depth) == [0, 1])
        #expect(harness.vm.foldedCallouts.isEmpty, "opened, or what is written would be hidden")
        let stored = try harness.stored()
        #expect(stored[0].children.count == 1)
        #expect(stored[0].content == .callout(
            kind: "warning", title: [InlineTextFfi(content: "Title", styles: [])], fold: .closed))
    }

    @Test func foldingWritesNothing() throws {
        let harness = try TypingHarness(text: "x")
        harness.vm.convertBlockContent(id: harness.blockId, to: .callout(kind: "tip", title: [], fold: .open))
        let before = try harness.stored().map(\.content)
        harness.vm.toggleFold(id: harness.blockId)
        #expect(harness.vm.foldedCallouts == [harness.blockId])
        #expect(try harness.stored().map(\.content) == before)
        harness.vm.toggleFold(id: harness.blockId)
        #expect(harness.vm.foldedCallouts.isEmpty)
    }
}
