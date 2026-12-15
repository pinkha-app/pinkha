import Testing
import Foundation
import PinkhaFFI
import PinkhaCore

/// Search caches its results and refreshes them on `loadGeneration`. These
/// tests pin the contract it relies on: every mutation that reloads the
/// library moves the counter.
@MainActor
@Suite("PinkhaStore — load generation drives cached views")
struct StoreLoadGenerationTests {

    private func makeStore() throws -> (PinkhaStore, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_gen_\(UUID().uuidString).db")
        return (PinkhaStore(api: try PinkhaApi(dbPath: db.path)), db)
    }

    @Test func renamingALeafMovesTheGeneration() throws {
        let (store, db) = try makeStore()
        defer { try? FileManager.default.removeItem(at: db) }
        let id = try #require(store.api).createLeaf(title: "Draft")
        store.load()
        let before = store.loadGeneration

        store.renameLeaf(id: id, newTitle: "Final")

        #expect(store.loadGeneration > before)
        #expect(store.allLeaves.first { $0.id == id }?.titlePlain == "Final")
    }

    @Test func pinningALeafMovesTheGeneration() throws {
        let (store, db) = try makeStore()
        defer { try? FileManager.default.removeItem(at: db) }
        let id = try #require(store.api).createLeaf(title: "Keep")
        store.load()
        let before = store.loadGeneration

        store.setLeafPinned(leafId: id, pinned: true)

        #expect(store.loadGeneration > before)
        #expect(!(store.allLeaves.first { $0.id == id }?.pinnedAt ?? "").isEmpty)
    }
}
