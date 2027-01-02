import Foundation
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import Testing
@testable import LeafFeature

/// The words said after an action, and what « Undo » puts back (#824).
@MainActor
@Suite struct ActionMessagesIntegrationTests {
    private let store: PinkhaStore
    private let api: PinkhaApi
    private let messages = BriefMessages()

    init() throws {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("action-messages-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        api = try PinkhaApi(dbPath: folder.appendingPathComponent("library.db").path)
        store = PinkhaStore(api: api)
    }

    private func shelf(of leaf: String) throws -> String? { try api.getLeafMeta(id: leaf).shelfId }

    @Test func aCompostedLeafComesBackToItsShelf() throws {
        let shelf = try api.createShelf(name: "Garden", parentId: nil)
        let leaf = try api.createLeaf(title: "One")
        try api.moveLeafToShelf(leafId: leaf, shelfId: shelf.id)

        store.compost(leaf: leaf, telling: messages)
        #expect(store.listDeletedLeaves().map(\.id) == [leaf])
        messages.undoCurrent()

        #expect(store.listDeletedLeaves().isEmpty)
        #expect(try self.shelf(of: leaf) == shelf.id)
    }

    @Test func aMovedLeafGoesBackToItsFormerShelfAndKeepsWhatWasDoneSince() throws {
        let from = try api.createShelf(name: "Garden", parentId: nil)
        let to = try api.createShelf(name: "Study", parentId: nil)
        let leaf = try api.createLeaf(title: "One")
        try api.moveLeafToShelf(leafId: leaf, shelfId: from.id)

        store.move(leaf: leaf, toShelf: to.id, telling: messages)
        #expect(messages.current?.text.contains("Study") == true)
        store.renameLeaf(id: leaf, newTitle: "Renamed")
        messages.undoCurrent()

        #expect(try shelf(of: leaf) == from.id)
        #expect(try api.getLeafMeta(id: leaf).titlePlain == "Renamed")
    }

    @Test func aMoveThatChangesNothingSaysNothing() throws {
        let leaf = try api.createLeaf(title: "One")
        store.move(leaf: leaf, toShelf: nil, telling: messages)
        #expect(messages.current == nil)
    }

    @Test func aMovedShelfGoesBackUnderItsFormerShelf() throws {
        let outer = try api.createShelf(name: "Outer", parentId: nil)
        let inner = try api.createShelf(name: "Inner", parentId: outer.id)
        store.load()

        store.move(shelf: inner.id, under: nil, telling: messages)
        #expect(store.listShelves().first { $0.id == inner.id }?.parentId == nil)
        messages.undoCurrent()

        #expect(store.listShelves().first { $0.id == inner.id }?.parentId == outer.id)
    }
}
