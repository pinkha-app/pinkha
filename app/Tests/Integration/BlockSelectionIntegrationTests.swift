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
}
