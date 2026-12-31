import Foundation
import Testing
@testable import LeafFeature
import PinkhaFFI

@Suite("A leaf added in a leaf — view model over the real FFI")
@MainActor
struct LeafInsertionIntegrationTests {
    private let api: PinkhaApi
    private let vm: LeafViewModel

    init() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_child_\(UUID().uuidString).db").path
        api = try PinkhaApi(dbPath: path)
        vm = LeafViewModel(leafId: try api.createLeaf(title: "Parent"), api: api)
        vm.load()
        vm.addBlock(type: .text)
        vm.addBlock(type: .divider)
    }

    @Test func aNewLeafIsNestedAndItsBlockGoesWhereItWasAsked() throws {
        #expect(vm.addNewChildLeaf(title: "Child", afterId: vm.blocks[0].id))
        guard case .leaf(let child) = vm.blocks[1].content else { Issue.record("no leaf block"); return }
        #expect(vm.blocks.count == 3)
        #expect(try api.getLeafMeta(id: child).titlePlain == "Child")
        #expect(try api.getLeafMeta(id: child).parentLeafId == vm.leafId)

        // The block goes, the leaf written meanwhile does not.
        vm.undo()
        #expect(vm.blocks.count == 2)
        #expect(try api.getLeafMeta(id: child).titlePlain == "Child")
    }

    @Test func aBlockTellsANestedLeafFromALink() throws {
        #expect(vm.addNewChildLeaf(title: "Child", afterId: nil))
        guard case .leaf(let child) = vm.blocks.last?.content else { Issue.record("no leaf block"); return }
        let nested = try #require(LinkedLeaf(id: child, shownIn: vm.leafId, api: api))
        #expect(nested.isNested && nested.title == "Child" && !nested.updatedAt.isEmpty)
        let other = try api.createLeaf(title: "Other")
        #expect(try #require(LinkedLeaf(id: other, shownIn: vm.leafId, api: api)).isNested == false)
        #expect(LinkedLeaf(id: UUID().uuidString, shownIn: vm.leafId, api: api) == nil)
    }

    @Test func anExistingLeafStaysWhereItIsFiled() throws {
        let other = try api.createLeaf(title: "Other")
        vm.addLeafReference(to: other, afterId: nil)
        guard case .leaf(let id) = vm.blocks.last?.content else { Issue.record("no leaf block"); return }
        #expect(id == other)
        #expect((try api.getLeafMeta(id: other).parentLeafId ?? "").isEmpty)
        let reopened = LeafViewModel(leafId: vm.leafId, api: api)
        reopened.load()
        #expect(reopened.blocks.last?.content == .leaf(id: other))
    }
}
