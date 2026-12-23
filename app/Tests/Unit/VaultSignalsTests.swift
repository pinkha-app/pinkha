import Testing
import Foundation
@testable import PinkhaCore

// The change signals of a vault, without a vault (PHASE-2-VAULT-APP § 3.4):
// the dirty-path queue and its debounce, the presenter's callbacks, and
// how a URL becomes a vault path.

/// Collects batches delivered by a queue.
private final class Batches: @unchecked Sendable {
    private let lock = NSLock()
    private var received: [VaultChangeBatch] = []
    func append(_ batch: VaultChangeBatch) { lock.withLock { received.append(batch) } }
    var all: [VaultChangeBatch] { lock.withLock { received } }

    func wait(count: Int, timeout: TimeInterval = 3) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if all.count >= count { return true }
            Thread.sleep(forTimeInterval: 0.01)
        }
        return all.count >= count
    }
}

@Suite("Vault signals — dirty paths and debounce")
struct VaultChangeQueueTests {

    @Test func aBurstOfSignalsIsOneBatch() {
        let queue = VaultChangeQueue(delay: .milliseconds(80))
        let batches = Batches()
        queue.setHandler { batches.append($0) }
        queue.mark("b.md")
        queue.mark("a.md")
        queue.mark("b.md")
        #expect(batches.wait(count: 1))
        Thread.sleep(forTimeInterval: 0.2)
        #expect(batches.all == [.paths(["a.md", "b.md"])])
    }

    @Test func eachNewSignalPushesTheBatchBack() {
        let queue = VaultChangeQueue(delay: .milliseconds(150))
        let batches = Batches()
        queue.setHandler { batches.append($0) }
        for name in ["1.md", "2.md", "3.md"] {
            queue.mark(name)
            Thread.sleep(forTimeInterval: 0.05)
        }
        #expect(batches.all.isEmpty, "still inside the window")
        #expect(batches.wait(count: 1))
        #expect(batches.all == [.paths(["1.md", "2.md", "3.md"])])
    }

    @Test func theVaultItselfMeansEverything() {
        let queue = VaultChangeQueue(delay: .milliseconds(50))
        queue.mark("a.md")
        queue.mark(nil)
        #expect(queue.take() == .everything)
        queue.mark("")
        #expect(queue.take() == .everything)
        #expect(queue.take() == nil, "taking empties the queue")
    }

    @Test func nothingIsLostBeforeTheHandlerIsSet() {
        let queue = VaultChangeQueue(delay: .milliseconds(30))
        queue.mark("early.md")
        Thread.sleep(forTimeInterval: 0.1)
        let batches = Batches()
        queue.setHandler { batches.append($0) }
        queue.mark("late.md")
        #expect(batches.wait(count: 1))
        #expect(batches.all == [.paths(["early.md", "late.md"])])
    }

    @MainActor
    @Test func batchesMergeWhileARefreshRuns() {
        #expect(PinkhaStore.merge(nil, .paths(["a"])) == .paths(["a"]))
        #expect(PinkhaStore.merge(.paths(["b", "a"]), .paths(["a", "c"])) == .paths(["a", "b", "c"]))
        #expect(PinkhaStore.merge(.paths(["a"]), .everything) == .everything)
        #expect(PinkhaStore.merge(.everything, .paths(["a"])) == .everything)
        #expect(VaultChangeBatch.everything.refreshArgument == nil)
        #expect(VaultChangeBatch.paths(["x"]).refreshArgument == ["x"])
    }
}

@Suite("Vault signals — the presenter")
struct VaultPresenterTests {

    private func makeRoot() throws -> URL {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-presenter-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    @Test func urlsBecomeVaultPathsAndPlaceholdersTheirRealName() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        #expect(VaultPaths.relative(root, under: root) == "")
        #expect(VaultPaths.relative(root.appendingPathComponent("Shelf/Note.md"), under: root) == "Shelf/Note.md")
        #expect(VaultPaths.relative(root.appendingPathComponent("Shelf/.Note.md.icloud"), under: root) == "Shelf/Note.md")
        #expect(VaultPaths.relative(root.deletingLastPathComponent().appendingPathComponent("other.md"), under: root) == nil)
    }

    @Test func everyCallbackOnlyMarks() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        let queue = VaultChangeQueue(delay: .seconds(60))
        let presenter = VaultPresenter(root: root, changes: queue)
        presenter.presentedSubitemDidChange(at: root.appendingPathComponent("a.md"))
        presenter.presentedSubitem(at: root.appendingPathComponent("b.md"), didMoveTo: root.appendingPathComponent("Shelf/b.md"))
        #expect(queue.take() == .paths(["Shelf/b.md", "a.md", "b.md"]))
        presenter.presentedItemDidChange()
        #expect(queue.take() == .everything)
        #expect(presenter.presentedItemURL == root)
        #expect(presenter.presentedItemOperationQueue.maxConcurrentOperationCount == 1)
        #expect(presenter.presentedItemOperationQueue !== OperationQueue.main)
    }

    @Test func deletionsAndWritersAreAnsweredAtOnce() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        let queue = VaultChangeQueue(delay: .seconds(60))
        let presenter = VaultPresenter(root: root, changes: queue)
        var answered = false
        presenter.accommodatePresentedSubitemDeletion(at: root.appendingPathComponent("gone.md")) { error in
            #expect(error == nil)
            answered = true
        }
        #expect(answered, "the completion handler runs before the method returns")
        #expect(queue.take() == .paths(["gone.md"]))
        var relinquished = false
        presenter.relinquishPresentedItem(toWriter: { reacquirer in
            #expect(reacquirer == nil)
            relinquished = true
        })
        #expect(relinquished)
    }

    @Test func pausingAndResumingAreIdempotent() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        let watcher = VaultWatcher(root: root, watchesContainer: false)
        #expect(!watcher.isActive)
        watcher.resume(); watcher.resume()
        #expect(watcher.isActive)
        #expect(NSFileCoordinator.filePresenters.contains { $0 === watcher.presenter })
        watcher.pause(); watcher.pause()
        #expect(!watcher.isActive)
        #expect(!NSFileCoordinator.filePresenters.contains { $0 === watcher.presenter })
    }
}
