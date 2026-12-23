import Foundation
import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

// The same cases as `tests/integration_numbered_lists.rs` on the vault side.

@Suite("Numbered list — the number comes from the place")
struct NumberedListOrdinalTests {

    private func row(_ content: BlockContentFfi, depth: Int = 0) -> EditableBlock {
        EditableBlock(id: UUID().uuidString, content: content, spans: [], done: false, depth: depth)
    }
    private func item(_ depth: Int = 0) -> EditableBlock { row(.numberedListItem([]), depth: depth) }

    private func numbers(_ blocks: [EditableBlock]) -> [Int?] {
        blocks.indices.map { blocks.numberedListOrdinal(at: $0) }
    }

    @Test func consecutiveItemsCountUp() {
        #expect(numbers([item(), item(), item()]) == [1, 2, 3])
    }

    @Test(arguments: [BlockContentFfi.text([]), .divider, .bulletedListItem([]), .todo(done: false, text: [])])
    func anotherBlockStartsASecondList(between: BlockContentFfi) {
        #expect(numbers([item(), item(), row(between), item()]) == [1, 2, nil, 1])
    }

    @Test func nestedItemsCountOnTheirOwnAndDoNotInterruptTheirList() {
        #expect(numbers([item(), item(1), item(1), item(2), item(1), item()]) == [1, 1, 2, 1, 3, 2])
    }

    @Test func aNestedParagraphBelongsToItsItem() {
        #expect(numbers([item(), row(.text([]), depth: 1), item()]) == [1, nil, 2])
    }

    @Test func eachParentHasItsOwnNestedList() {
        #expect(numbers([item(), item(1), item(), item(1)]) == [1, 1, 2, 1])
    }

    @Test func outOfRangeHasNoNumber() {
        #expect([item()].numberedListOrdinal(at: 4) == nil)
    }
}
