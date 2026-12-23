import Testing
import Foundation
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

/// The pure decision behind backspace at the start of a text block. Its rule
/// is that no text may disappear.
@Suite("Backspace at the start of a block — the decision")
struct BackspaceAtStartTests {

    private func row(_ id: String, _ content: BlockContentFfi, depth: Int = 0) -> EditableBlock {
        EditableBlock(id: id, content: content, spans: content.spansOrEmpty, done: false, depth: depth)
    }

    private let words = [InlineTextFfi(content: "words", styles: [])]
    private var text: BlockContentFfi { .text(words) }

    /// Every block kind whose content ignores spans, so a merge into it
    /// would drop the text.
    static var nonAbsorbing: [BlockContentFfi] { [
        .verse(reference: "bereshit/bereshit-1?v=1", passage: nil),
        .embed(url: "https://example.com"),
        .image(file: "a.jpg", caption: [], width: .full),
        .book(id: UUID().uuidString),
        .leaf(id: UUID().uuidString),
        .breadcrumb,
        .code(language: "swift", text: "let x = 1"),
        .raw(markdown: "> [!note] x"),
        .unknown(.string("PageBreak")),
    ] }

    static var absorbing: [BlockContentFfi] { [
        .text([]),
        .heading(level: 2, text: []),
        .quote(icon: "", text: []),
        .quote(icon: "💡", text: []),
        .todo(done: true, text: []),
        .bulletedListItem([]),
        .numberedListItem([]),
    ] }

    @Test("text merges into a block whose content is its spans")
    func mergesIntoTextLikeBlocks() {
        for previous in Self.absorbing {
            let blocks = [row("p", previous), row("t", text)]
            #expect(BackspaceAtStart.decide(blocks: blocks, at: 1) == .mergeIntoPrevious(id: "p"),
                    "after \(previous)")
        }
    }

    @Test("never merges into a block that would drop the text")
    func keepsAfterNonTextBlocks() {
        for previous in Self.nonAbsorbing {
            let blocks = [row("p", previous), row("t", text)]
            #expect(BackspaceAtStart.decide(blocks: blocks, at: 1) == .keep, "after \(previous)")
        }
    }

    @Test func aPrecedingDividerIsDeletedAndTheTextStays() {
        let blocks = [row("a", text), row("d", .divider), row("t", text)]
        let action = BackspaceAtStart.decide(blocks: blocks, at: 2)
        #expect(action == .deletePreviousDivider(id: "d"))
        #expect(!action.removesBlock)
    }

    @Test func aDividerIsKeptWhenTheTextIsNestedUnderIt() {
        // Deleting the divider would delete its subtree, this block included.
        let blocks = [row("d", .divider), row("t", text, depth: 1)]
        #expect(BackspaceAtStart.decide(blocks: blocks, at: 1) == .keep)
    }

    @Test func theFirstBlockMergesIntoTheTitle() {
        let action = BackspaceAtStart.decide(blocks: [row("t", text)], at: 0)
        #expect(action == .mergeIntoTitle)
        #expect(action.removesBlock)
    }

    @Test func aBlockWithNestedBlocksNeverMerges() {
        // The merge deletes the block, and its children with it.
        let first = [row("t", text), row("c", text, depth: 1)]
        #expect(BackspaceAtStart.decide(blocks: first, at: 0) == .keep)
        let later = [row("p", text), row("t", text), row("c", text, depth: 1)]
        #expect(BackspaceAtStart.decide(blocks: later, at: 1) == .keep)
    }

    @Test func aNestedBlockMergesIntoItsParentRow() {
        let blocks = [row("p", text), row("t", text, depth: 1)]
        #expect(BackspaceAtStart.decide(blocks: blocks, at: 1) == .mergeIntoPrevious(id: "p"))
    }

    @Test func aCaptionNeverMergesUp() {
        let blocks = [row("p", text), row("i", .image(file: "a.jpg", caption: words, width: .full))]
        #expect(BackspaceAtStart.decide(blocks: blocks, at: 1) == .keep)
    }

    @Test func anOutOfRangeIndexChangesNothing() {
        #expect(BackspaceAtStart.decide(blocks: [], at: 0) == .keep)
        #expect(BackspaceAtStart.decide(blocks: [row("t", text)], at: 3) == .keep)
    }
}
