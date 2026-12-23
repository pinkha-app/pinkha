import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore
@testable import LeafFeature

// Opening a vault without the document picker (PHASE-2-VAULT-APP § 2.3,
// § 6.4): bookmarks are played by `FakeBookmarks`, folders are temporary.

/// A bookmark is the folder's path, prefixed by its kind; the test decides
/// which kinds resolve, which are stale, and whether access is granted.
private final class FakeBookmarks: BookmarkSystem, @unchecked Sendable {
    private let lock = NSLock()
    var resolvable: Set<String> = ["minimal", "full"]
    var stale = false
    var grantsAccess = true
    private(set) var started = 0
    private(set) var stopped = 0
    private(set) var made = 0

    func resolve(_ data: Data) throws -> (url: URL, isStale: Bool) {
        let text = String(decoding: data, as: UTF8.self)
        let (kind, path) = (String(text.prefix { $0 != ":" }), String(text.drop { $0 != ":" }.dropFirst()))
        guard lock.withLock({ resolvable.contains(kind) }) else {
            throw CocoaError(.fileNoSuchFile)
        }
        return (URL(fileURLWithPath: path), lock.withLock { stale })
    }

    func bookmark(for url: URL, minimal: Bool) throws -> Data {
        lock.withLock { made += 1 }
        return Data("\(minimal ? "minimal" : "full"):\(url.path)".utf8)
    }

    func startAccessing(_ url: URL) -> Bool {
        lock.withLock {
            guard grantsAccess else { return false }
            started += 1
            return true
        }
    }

    func stopAccessing(_ url: URL) { lock.withLock { stopped += 1 } }
}

private struct Sandbox {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-registry-\(UUID().uuidString)", isDirectory: true)
    var support: URL { base.appendingPathComponent("Support", isDirectory: true) }
    var caches: URL { base.appendingPathComponent("Caches", isDirectory: true) }
    var picked: URL { base.appendingPathComponent("Obsidian/Notes", isDirectory: true) }
    var pinkha: URL { base.appendingPathComponent("Container/Documents/Library", isDirectory: true) }

    func registry(_ bookmarks: FakeBookmarks, iCloud: Bool = true) -> VaultRegistry {
        let pinkha = self.pinkha
        return VaultRegistry(supportDirectory: support, cachesDirectory: caches, system: bookmarks) { kind in
            switch kind {
            case .pinkhaCloud: iCloud ? pinkha : nil
            case .pinkhaLocal: pinkha
            case .picked: nil
            }
        }
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@Suite("Vault registry — bookmarks and opening")
struct VaultRegistryTests {

    @Test func theBackendRoundTripsThroughItsStoredValue() {
        #expect(LibraryBackend(storageValue: LibraryBackend.classic.storageValue) == .classic)
        #expect(LibraryBackend(storageValue: LibraryBackend.vault(key: "abc").storageValue) == .vault(key: "abc"))
        // Anything else is the classic library, never an empty vault.
        #expect(LibraryBackend(storageValue: nil) == .classic)
        #expect(LibraryBackend(storageValue: "vault:") == .classic)
        #expect(LibraryBackend(storageValue: "garbage") == .classic)
    }

    @Test func aPickedFolderOpensThroughItsMinimalBookmark() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        #expect(record.kind == .picked)
        #expect(record.displayName == "Obsidian ▸ Notes")
        #expect(record.bookmark != nil && record.fullBookmark != nil)

        let access = try registry.open(key: record.key).get()
        #expect(access.root.path == box.picked.path)
        #expect(access.bookmarkUsed == "minimal")
        access.close()
        access.close()
        // `addPicked` and `open` each balance their access, once.
        #expect(bookmarks.started == bookmarks.stopped)
    }

    @Test func theFullBookmarkStandsInWhenTheMinimalOneDoesNotResolve() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        bookmarks.resolvable = ["full"]
        let access = try registry.open(key: record.key).get()
        #expect(access.bookmarkUsed == "full")
    }

    @Test func aStaleBookmarkIsReplacedByAFreshOne() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        let madeBefore = bookmarks.made
        bookmarks.stale = true
        _ = try registry.open(key: record.key).get()
        #expect(bookmarks.made == madeBefore + 2, "both bookmarks are made again from the resolved URL")
        #expect(registry.record(key: record.key)?.key == record.key, "same vault, same key, same index")
    }

    @Test func aBookmarkThatNoLongerResolvesIsUnreachableNeverAnEmptyVault() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        bookmarks.resolvable = []
        guard case .failure(.bookmarkUnresolvable) = registry.open(key: record.key) else {
            Issue.record("an unresolvable bookmark must fail"); return
        }
        #expect(registry.records() == [record], "the record stays, to be picked again")
    }

    @Test func aRefusedAccessIsAccessDenied() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        bookmarks.grantsAccess = false
        #expect(registry.open(key: record.key).failureValue == .accessDenied)
    }

    @Test func aMissingFolderIsNeverCreatedAgain() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        let bookmarks = FakeBookmarks()
        let registry = box.registry(bookmarks)
        let record = try registry.addPicked(url: box.picked)
        try FileManager.default.removeItem(at: box.picked)
        #expect(registry.open(key: record.key).failureValue == .folderMissing)
        #expect(!FileManager.default.fileExists(atPath: box.picked.path))
        #expect(bookmarks.started == bookmarks.stopped)
    }

    @Test func pinkhasICloudVaultNeverFallsBackOnTheDevice() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        let bookmarks = FakeBookmarks()
        let record = try box.registry(bookmarks, iCloud: true).pinkhaVault(iCloudAvailable: true)
        #expect(record.kind == .pinkhaCloud)
        // iCloud gone: unreachable, not an empty local folder in its place.
        #expect(box.registry(bookmarks, iCloud: false).open(key: record.key).failureValue == .iCloudUnavailable)
        #expect(!FileManager.default.fileExists(atPath: box.pinkha.path))
        // Back: it opens, and creates its own folder.
        let access = try box.registry(bookmarks, iCloud: true).open(key: record.key).get()
        #expect(access.root.path == box.pinkha.path)
        #expect(FileManager.default.fileExists(atPath: box.pinkha.path))
    }

    @Test func pinkhasVaultIsChosenOnceAndKept() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        let registry = box.registry(FakeBookmarks())
        let first = try registry.pinkhaVault(iCloudAvailable: true)
        let again = try registry.pinkhaVault(iCloudAvailable: true)
        #expect(first.key == again.key, "the same vault keeps its index")
        #expect(registry.records().count == 1)
    }

    @Test func anUnknownKeyIsUnknown() {
        let box = Sandbox(); defer { box.cleanUp() }
        #expect(box.registry(FakeBookmarks()).open(key: "nope").failureValue == .unknownVault)
    }

    @Test func theIndexAndTheCacheLiveOutsideTheVault() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        let registry = box.registry(FakeBookmarks())
        let index = try registry.indexPath(for: "k1")
        let cache = try registry.cacheDirectory(for: "k1")
        #expect(index == box.support.appendingPathComponent("k1/index.db").path)
        #expect(cache == box.caches.appendingPathComponent("k1").path)
    }

    @Test func vaultsJsonUsesTheDocumentedShape() throws {
        let box = Sandbox(); defer { box.cleanUp() }
        try FileManager.default.createDirectory(at: box.picked, withIntermediateDirectories: true)
        _ = try box.registry(FakeBookmarks()).addPicked(url: box.picked)
        let json = try String(contentsOf: box.support.appendingPathComponent("vaults.json"), encoding: .utf8)
        #expect(json.contains("\"display_name\""))
        #expect(json.contains("\"kind\" : \"picked\""))
        #expect(json.contains("\"full_bookmark\""))
    }
}

@Suite("Launch census — vault verdicts")
struct VaultLaunchCensusTests {

    @Test func anUnreachableVaultIsAlarmingAndNamedApart() {
        let verdict = LaunchVerdict.vaultUnreachable(reason: "accessDenied")
        #expect(verdict.isAlarming)
        #expect(verdict.label == "vaultUnreachable")
    }

    @Test func theStoredRecordGoesBackToRustUnchanged() {
        func record(_ leaves: UInt32) -> VaultLaunchRecordFfi {
            VaultLaunchRecordFfi(
                vaultKey: "k", reachable: true, containerMarkerFound: true,
                census: LibraryCensusFfi(liveLeaves: leaves, compostedLeaves: 1, liveBooks: leaves / 6, liveShelves: leaves / 4),
                placeholders: leaves / 4)
        }
        let stored = StoredVaultLaunch(date: Date(), record: record(12))
        #expect(stored.ffi == record(12))
        #expect(stored.launchRecord.liveLeaves == 12)
        // The verdict is Rust's (R7): something there before, nothing now.
        #expect(evaluateVaultLaunch(previous: stored.ffi, current: record(0)).verdict == .libraryVanished)
        let unreachable = VaultLaunchRecordFfi(
            vaultKey: "k", reachable: false, containerMarkerFound: true,
            census: LibraryCensusFfi(liveLeaves: 0, compostedLeaves: 0, liveBooks: 0, liveShelves: 0),
            placeholders: 0)
        let assessment = evaluateVaultLaunch(previous: stored.ffi, current: unreachable)
        #expect(assessment.verdict == .vaultUnreachable)
        #expect(!assessment.remember, "an unreachable vault never becomes the reference")
    }

    @Test func eachVaultIsComparedWithItselfOnly() {
        #expect(LaunchCensus.keychainKey(vault: nil) == LaunchCensus.keychainKey)
        #expect(LaunchCensus.keychainKey(vault: "a") != LaunchCensus.keychainKey(vault: "b"))
        #expect(LaunchCensus.keychainKey(vault: "a") != LaunchCensus.keychainKey)
    }
}

@MainActor
@Suite("Tab manager — one library at a time")
struct TabManagerLibrarySwitchTests {

    @Test func switchingLibrariesKeepsEachOnesRecentlyViewed() {
        let scope = "vault.test-\(UUID().uuidString)"
        let key = "com.pinkha.recentlyViewed.v1.\(scope)"
        defer { UserDefaults.standard.removeObject(forKey: key) }
        UserDefaults.standard.set(["vault-leaf"], forKey: key)

        let tabs = TabManager()
        let classic = tabs.recentlyViewed
        tabs.switchLibrary(scope: scope)
        #expect(tabs.recentlyViewed == ["vault-leaf"])
        #expect(tabs.openTabs.isEmpty)
        tabs.switchLibrary(scope: nil)
        #expect(tabs.recentlyViewed == classic, "the classic list was not overwritten by the vault's")
    }
}

private extension Result {
    var failureValue: Failure? {
        if case .failure(let failure) = self { return failure }
        return nil
    }
}
