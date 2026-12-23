import Foundation
import Testing
@testable import LeafFeature
import PinkhaFFI

@Suite("Editing several blocks at once — view model over the real FFI")
@MainActor
struct BlockSelectionIntegrationTests {
    private let api: PinkhaApi
    private let vm: LeafViewModel

    /// Fruit [Apple, Pear], Vegetables, a picture, a bold paragraph.
    init() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_selection_\(UUID().uuidString).db").path
        api = try PinkhaApi(dbPath: path)
        let leafId = try api.createLeaf(title: "Selection")
        let blocks = [
            Self.bullet("Fruit", [Self.bullet("Apple"), Self.bullet("Pear")]),
            Self.bullet("Vegetables"),
            BlockFfi(id: UUID().uuidString, content: .image(file: "p.jpg", caption: [], width: .full)),
            BlockFfi(id: UUID().uuidString, content: .text([InlineTextFfi(content: "Bold", styles: [.bold])])),
        ]
        for (index, block) in blocks.enumerated() {
            let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
            try api.insertBlockTree(leafId: leafId, blockJson: json, parentId: nil, index: UInt32(index))
        }
        vm = LeafViewModel(leafId: leafId, api: api)
        vm.load()
    }

    private static func bullet(_ text: String, _ children: [BlockFfi] = []) -> BlockFfi {
        BlockFfi(id: UUID().uuidString,
                 content: .bulletedListItem([InlineTextFfi(content: text, styles: [])]),
                 children: children)
    }

    private func id(_ text: String) -> String {
        vm.blocks.first { $0.plainText == text }?.id ?? "missing"
    }

    private var outline: [String] { vm.blocks.map { "\($0.depth) \($0.plainText)" } }

    /// The blocks as saved, whatever the view model shows.
    private func saved() throws -> [EditableBlock] {
        LeafViewModel.flattenBlocks(try api.getLeaf(id: vm.leafId).blocks, depth: 0)
    }

    /// Runs an action and checks: the screen shows what is saved, one undo
    /// brings everything back, one redo does it again.
    private func checkOneStep(_ action: () -> Void) throws {
        let before = vm.blocks
        action()
        let after = vm.blocks
        #expect(after != before)
        #expect(try saved() == after)
        vm.undo()
        #expect(vm.blocks == before)
        #expect(try saved() == before)
        #expect(!vm.canUndo)
        vm.redo()
        #expect(vm.blocks == after)
        #expect(try saved() == after)
    }

    @Test(arguments: [
        BlockSelectionActionFfi.changeKind(kind: .callout),
        .setTextColor(color: "red"), .setBackgroundColor(color: "blue"),
        .indent, .duplicate, .delete,
    ])
    func eachActionIsOneSaveAndOneUndo(_ action: BlockSelectionActionFfi) throws {
        let ids: Set = [id("Pear"), id("Vegetables"), id("Bold")]
        try checkOneStep { vm.editBlocks(ids, action) }
    }

    @Test func outdentIsOneUndo() throws {
        try checkOneStep { vm.editBlocks([id("Apple"), id("Pear")], .outdent) }
    }

    @Test func aMovedParentBringsItsChildrenInOneUndo() throws {
        try checkOneStep { vm.moveBlocks([id("Fruit")], before: id("Bold")) }
        #expect(Array(outline.prefix(2)) == ["0 Vegetables", "0 "])
        #expect(Array(outline.dropFirst(2).prefix(3)) == ["0 Fruit", "1 Apple", "1 Pear"])
    }

    /// Before: the children were moved on screen only, and came back where
    /// they were at the next opening.
    @Test func aMovedChildIsStillThereAfterReopening() throws {
        vm.moveBlocks([id("Pear")], before: id("Apple"))
        let reopened = LeafViewModel(leafId: vm.leafId, api: api)
        reopened.load()
        #expect(reopened.blocks.prefix(3).map(\.plainText) == ["Fruit", "Pear", "Apple"])
        #expect(reopened.blocks == vm.blocks)
    }

    @Test func thePictureIsSkippedAndTheBoldWordStaysBold() throws {
        let picture = vm.blocks.first { $0.content.isImage }
        let outcome = vm.editBlocks(Set(vm.blocks.map(\.id)), .changeKind(kind: .todo))
        #expect(outcome?.skipped == 1)
        #expect(outcome?.changed == 5)
        #expect(vm.blocks.first { $0.content.isImage } == picture)
        #expect(vm.blocks.last?.content == .todo(done: false, text: [InlineTextFfi(content: "Bold", styles: [.bold])]))
    }

    @Test func textStillBeingTypedIsKeptByAnAction() throws {
        vm.saveBlock(id: id("Bold"), spans: [InlineTextFfi(content: "Typed now", styles: [])])
        vm.editBlocks([id("Vegetables")], .setTextColor(color: "red"))
        #expect(vm.blocks.last?.plainText == "Typed now")
        #expect(try saved().last?.plainText == "Typed now")
    }

    @Test func anActionWithNothingToDoLeavesNoUndoStep() {
        vm.editBlocks([id("Fruit")], .indent)
        vm.moveBlocks([id("Fruit")], before: id("Vegetables"))
        #expect(!vm.canUndo)
    }

    @Test func aFailedActionShowsItsErrorAndKeepsTheScreen() {
        let before = vm.blocks
        let orphan = LeafViewModel(leafId: UUID().uuidString, api: api)
        #expect(orphan.editBlocks(["not-an-id"], .delete) == nil)
        #expect(orphan.errorMessage != nil)
        #expect(vm.blocks == before)
    }

    // MARK: "Change to" from one block's menu

    /// Every kind of block there is, each holding something to lose.
    private static let everyKind: [BlockContentFfi] = {
        let text = [InlineTextFfi(content: "Kept", styles: [.italic])]
        return [
            .text(text), .heading(level: 2, text: text), .quote(icon: "", text: text),
            .quote(icon: "🌿", text: text), .todo(done: true, text: text),
            .bulletedListItem(text), .numberedListItem(text), .code(language: "swift", text: "Kept"),
            .divider, .breadcrumb, .book(id: UUID().uuidString.lowercased()),
            .leaf(id: UUID().uuidString.lowercased()), .embed(url: "https://example.com"),
            .image(file: "p.jpg", caption: text, width: .small),
            .verse(reference: "sample/sample-1?v=1", passage: nil), .raw(markdown: "| Kept |"),
        ]
    }()

    /// It used to rebuild the block from its spans, which a code block, an
    /// embed or a sub-page link does not have: they came out empty.
    @Test(arguments: everyKind)
    func changingOneBlockKeepsItsContentOrLeavesItAlone(_ content: BlockContentFfi) throws {
        let id = try vm.insertNewBlock(content, spans: content.spansOrEmpty, afterId: nil)
        vm.startNewUndoStep()
        let before = try #require(vm.blocks.last)

        for type in NewBlockType.convertible {
            let kind = try #require(type.blockKind)
            let outcome = try #require(vm.editBlocks([id], .changeKind(kind: kind)))
            let after = try #require(vm.blocks.last)
            #expect((outcome.skipped == 0) == content.canChangeKind, "the menu and Rust disagree")
            if content.canChangeKind {
                #expect(after.plainText == "Kept")
            } else {
                #expect(after == before)
            }
            #expect(try saved() == vm.blocks)
        }
    }
}
