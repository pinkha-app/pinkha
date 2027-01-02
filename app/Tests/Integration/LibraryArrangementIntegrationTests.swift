import Foundation
import PinkhaCore
import PinkhaFFI
import Testing
@testable import LibraryFeature

/// The order made by hand in the Library, from the drag to the list.
@Suite("Library — the order made by hand")
@MainActor
struct LibraryArrangementIntegrationTests {
    @Test func aDraggedRowStaysWhereItWasLeftAndThePinsDoNotMove() throws {
        let path = FileManager.default.temporaryDirectory.appending(path: "arrangement-\(UUID().uuidString).db")
        defer { try? FileManager.default.removeItem(at: path) }
        let api = try PinkhaApi(dbPath: path.path)
        for title in ["A", "B", "C"] { _ = try api.createLeaf(title: title) }
        func shown(_ arrangement: String) throws -> [WorkspaceItem] {
            LibraryOrdering.sorted(try api.listLeaves().map(WorkspaceItem.leaf), by: .manual, ascending: false,
                                   arrangement: arrangement, api: api, recentlyViewed: [])
        }
        let before = try shown("")
        let arrangement = Arrangement.moving(before, from: [2], to: 0, in: "", api: api)
        let after = try shown(arrangement)
        #expect(after.map(\.id) == [before[2].id, before[0].id, before[1].id])
        // The Pinned section's own order is the leaves' `manualOrder`.
        #expect(after.allSatisfy { $0.manualOrder == nil })

        let new = try api.createLeaf(title: "D")
        #expect(try shown(arrangement).first?.id == new)
    }

    /// #783: a row moved inside one group leaves the others where they were.
    @Test func aRowMovedInAGroupKeepsTheRestAsItWasOnScreen() throws {
        let path = FileManager.default.temporaryDirectory.appending(path: "arrangement-\(UUID().uuidString).db")
        defer { try? FileManager.default.removeItem(at: path) }
        let api = try PinkhaApi(dbPath: path.path)
        for title in ["Apple", "Bark", "Birch", "Cedar"] { _ = try api.createLeaf(title: title) }
        func sorted(by key: LibraryView.SortKey, _ arrangement: String = "") throws -> [WorkspaceItem] {
            LibraryOrdering.sorted(try api.listLeaves().map(WorkspaceItem.leaf), by: key, ascending: true,
                                   arrangement: arrangement, api: api, recentlyViewed: [])
        }
        let groups = LibraryOrdering.grouped(try sorted(by: .name), by: .name, ascending: true, recentlyViewed: [])
        let onScreen = Arrangement.stored(groups.flatMap(\.items).map(\.id))
        let moved = Arrangement.moving(groups[1].items, from: [1], to: 0, in: onScreen, api: api)
        #expect(try sorted(by: .manual, moved).map(\.titlePlain) == ["Apple", "Birch", "Bark", "Cedar"])
    }
}
