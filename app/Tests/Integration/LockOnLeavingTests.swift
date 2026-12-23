import Testing
import Foundation
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature

// « Lock a leaf when leaving it » (#532), against the real library: what was
// typed is written before the lock, and a leaf already locked is not
// written again.

@MainActor
@Suite("LeafViewModel — locking on leaving")
struct LockOnLeavingTests {

    @MainActor
    private struct Fixture {
        let api: PinkhaApi
        let vm: LeafViewModel
        let url: URL

        init() throws {
            url = FileManager.default.temporaryDirectory
                .appendingPathComponent("pinkha_lock_\(UUID().uuidString).db")
            api = try PinkhaApi(dbPath: url.path)
            vm = LeafViewModel(leafId: try api.createLeaf(title: "Leaf"), api: api)
            vm.load()
        }

        func updatedAt() throws -> String { try api.getLeafMeta(id: vm.leafId).updatedAt }

        /// The leaf as another editor would read it.
        func reread() -> LeafViewModel {
            let other = LeafViewModel(leafId: vm.leafId, api: api)
            other.load()
            return other
        }

        func cleanup() { try? FileManager.default.removeItem(at: url) }
    }

    @Test func aPendingTypingBurstIsWrittenBeforeTheLock() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.addBlock(type: .text)
        let id = try #require(f.vm.blocks.first?.id)
        f.vm.saveBlock(id: id, spans: [InlineTextFfi(content: "typed just now", styles: [])])
        f.vm.title = "Renamed just now"
        #expect(!f.vm.blockBurstAnchor.isEmpty)

        f.vm.lockOnLeaving()

        #expect(f.vm.blockBurstAnchor.isEmpty)
        let stored = f.reread()
        #expect(stored.locked)
        #expect(stored.title == "Renamed just now")
        #expect(stored.blocks.first?.spans.map(\.content).joined() == "typed just now")
    }

    @Test func aLockedLeafKeepsItsModificationDate() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.lockOnLeaving()
        let lockedAt = try f.updatedAt()
        f.vm.lockOnLeaving()
        f.reread().lockOnLeaving()
        #expect(try f.updatedAt() == lockedAt)
    }

    /// Undo after coming back must reach the last edit, not the lock.
    @Test func theLockIsNotAnUndoStep() throws {
        let f = try Fixture(); defer { f.cleanup() }
        let couldUndo = f.vm.canUndo
        f.vm.lockOnLeaving()
        #expect(f.vm.canUndo == couldUndo)
    }

    /// An edit that could not be written needs an editor to be met in.
    @Test func aLeafWithAnUnresolvedErrorStaysOpen() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.errorMessage = "Could not save"
        f.vm.lockOnLeaving()
        #expect(!f.vm.locked)
        #expect(!f.reread().locked)
    }

    // MARK: - Turning off the full text a lock brought on (#568)

    private func fullText(_ vm: LeafViewModel) -> ReaderMode {
        let reader = ReaderMode()
        reader.activateAutomatically(for: vm.leafId) { vm.saveLocked(false) }
        return reader
    }

    @Test func turningOffFullTextUnlocksTheStoredLeaf() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.saveLocked(true)
        let reader = fullText(f.vm)
        reader.exit()
        #expect(!reader.isActive)
        #expect(!f.vm.locked)
        #expect(!f.reread().locked)

        f.vm.lockOnLeaving()
        #expect(f.reread().locked, "« Lock a leaf when leaving it » still locks it again")
    }

    /// The bars come back all the same, the error shows, and the lock on
    /// screen says what the library says.
    @Test func aRefusedUnlockStillGivesTheBarsBack() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.saveLocked(true)
        let reader = fullText(f.vm)
        try f.api.deleteLeaf(id: f.vm.leafId)
        try f.api.purgeLeaf(id: f.vm.leafId)
        reader.exit()
        #expect(!reader.isActive)
        #expect(f.vm.errorMessage != nil)
        #expect(f.vm.locked)
    }
}
