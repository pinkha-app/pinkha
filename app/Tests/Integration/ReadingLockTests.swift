import Testing
import Foundation
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature

// « Lock a leaf while reading it » (#649), against the real library: the lock
// is on screen, and leaves no trace in the library.

@MainActor
@Suite("LeafViewModel — locking while reading")
struct ReadingLockTests {

    @MainActor
    private struct Fixture {
        let api: PinkhaApi
        let vm: LeafViewModel
        let url: URL

        init() throws {
            url = FileManager.default.temporaryDirectory
                .appendingPathComponent("pinkha_reading_lock_\(UUID().uuidString).db")
            api = try PinkhaApi(dbPath: url.path)
            vm = LeafViewModel(leafId: try api.createLeaf(title: "Leaf"), api: api)
            vm.load()
        }

        func updatedAt() throws -> String { try api.getLeafMeta(id: vm.leafId).updatedAt }

        func isLockedInLibrary() -> Bool {
            let other = LeafViewModel(leafId: vm.leafId, api: api)
            other.load()
            return other.locked
        }

        func cleanup() { try? FileManager.default.removeItem(at: url) }
    }

    @Test func readingLocksTheScreenAndNotTheLibrary() throws {
        let f = try Fixture(); defer { f.cleanup() }
        let before = try f.updatedAt()
        let couldUndo = f.vm.canUndo
        f.vm.lockWhileReading()
        #expect(f.vm.locked)
        #expect(f.vm.isLockedByReading)
        #expect(!f.isLockedInLibrary())
        f.vm.load()
        #expect(f.vm.locked, "reading the leaf again must not open it")
        f.vm.unlockAfterReading()
        #expect(!f.vm.locked)
        #expect(try f.updatedAt() == before)
        #expect(f.vm.canUndo == couldUndo)
    }

    @Test func aLockTheReaderSetIsTheirs() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.saveLocked(true)
        f.vm.lockWhileReading()
        #expect(!f.vm.isLockedByReading)
        f.vm.unlockAfterReading()
        #expect(f.vm.locked)
        #expect(f.isLockedInLibrary())
    }

    /// Otherwise the lock would close again a second after they opened it.
    @Test func openingTheLockByHandKeepsTheLeafOpen() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.lockWhileReading()
        f.vm.saveLocked(false)
        #expect(!f.vm.locked)
        #expect(f.vm.staysOpen)
        #expect(!f.vm.isLockedByReading)
    }

    @Test func leavingWritesTheLockAndTheDoubleTapStillOpensIt() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.lockWhileReading()
        f.vm.lockOnLeaving()
        #expect(f.isLockedInLibrary())
        #expect(f.vm.isLockedByReading)
        f.vm.unlockAfterReading()
        #expect(!f.isLockedInLibrary())
    }

    @Test func whatWasTypedIsWrittenBeforeTheLock() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.addBlock(type: .text)
        let id = try #require(f.vm.blocks.first?.id)
        #expect(!f.vm.hasSomethingToRead)
        f.vm.saveBlock(id: id, spans: [InlineTextFfi(content: "typed just now", styles: [])])
        #expect(f.vm.hasSomethingToRead)
        f.vm.lockWhileReading()
        #expect(f.vm.blockBurstAnchor.isEmpty)
        #expect(try f.api.getLeafJson(id: f.vm.leafId).contains("typed just now"))
    }

    @Test func aLeafWithAnUnresolvedErrorStaysOpen() throws {
        let f = try Fixture(); defer { f.cleanup() }
        f.vm.errorMessage = "Could not save"
        f.vm.lockWhileReading()
        #expect(!f.vm.locked)
    }
}
