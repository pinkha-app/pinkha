import Testing
@testable import LeafFeature
import PinkhaFFI

@Suite("Block selection — what a tap or a drag covers")
struct BlockSelectionTests {
    /// a [b [c], d], e
    private let blocks = [("a", 0), ("b", 1), ("c", 2), ("d", 1), ("e", 0)].map { id, depth in
        var block = EditableBlock(id: id, content: .text([]), spans: [], done: false)
        block.depth = depth
        return block
    }

    @Test func aBlockIsSelectedWithItsChildren() {
        #expect(BlockSelection.toggling("a", in: [], blocks: blocks) == ["a", "b", "c", "d"])
        #expect(BlockSelection.toggling("b", in: ["e"], blocks: blocks) == ["b", "c", "e"])
        #expect(BlockSelection.toggling("e", in: [], blocks: blocks) == ["e"])
    }

    @Test func aChildCanBeTakenOutAlone() {
        #expect(BlockSelection.toggling("b", in: ["a", "b", "c", "d"], blocks: blocks) == ["a", "d"])
    }

    @Test func aDragCarriesTheChildrenOrTheWholeSelection() {
        #expect(BlockSelection.carried(by: "b", selection: ["e"], blocks: blocks) == ["b", "c"])
        #expect(BlockSelection.carried(by: "e", selection: ["e", "b"], blocks: blocks) == ["b", "c", "e"])
        #expect(BlockSelection.carried(by: "gone", selection: [], blocks: blocks).isEmpty)
    }
}
