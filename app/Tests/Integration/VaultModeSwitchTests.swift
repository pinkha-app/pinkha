import Testing
import Foundation
import CryptoKit
import PinkhaFFI
@testable import PinkhaCore

// Switching between the classic library and a vault, through the real
// `PinkhaStore`, the real FFI and the real `CoordinatedVaultFiles`
// (PHASE-2-VAULT-APP § 6.1, § 8.1 S2). Registries live in temporary
// folders; the app's own are never touched.

/// A temporary world: a classic database, a vault folder, a registry.
private struct World {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-switch-\(UUID().uuidString)", isDirectory: true)
    var database: URL { base.appendingPathComponent("Classic/pinkha.db") }
    var vault: URL { base.appendingPathComponent("Vault", isDirectory: true) }

    var registry: VaultRegistry {
        let vault = self.vault
        return VaultRegistry(
            supportDirectory: base.appendingPathComponent("Support/Vaults", isDirectory: true),
            cachesDirectory: base.appendingPathComponent("Caches/Vaults", isDirectory: true),
            pinkhaRoot: { _ in vault })
    }

    init() throws {
        try FileManager.default.createDirectory(
            at: database.deletingLastPathComponent(), withIntermediateDirectories: true)
    }

    /// SHA-256 of every file of the classic library's folder, by name.
    func classicFingerprints() throws -> [String: String] {
        let dir = database.deletingLastPathComponent()
        var out: [String: String] = [:]
        for name in try FileManager.default.contentsOfDirectory(atPath: dir.path) {
            let data = try Data(contentsOf: dir.appendingPathComponent(name))
            out[name] = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        }
        return out
    }

    func markdownFiles() -> [String] {
        (try? FileManager.default.contentsOfDirectory(atPath: vault.path))?
            .filter { $0.hasSuffix(".md") }.sorted() ?? []
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@MainActor
private func waitUntilSettled(_ store: PinkhaStore, timeout: Duration = .seconds(15)) async {
    let clock = ContinuousClock()
    let deadline = clock.now + timeout
    while store.vaultStatus == .opening, clock.now < deadline {
        try? await Task.sleep(for: .milliseconds(50))
    }
}

@MainActor
@Suite("Vault mode — switching libraries", .serialized)
struct VaultModeSwitchTests {

    @Test func aRoundTripThroughAVaultLeavesTheClassicLibraryByteForByte() async throws {
        let world = try World(); defer { world.cleanUp() }
        // The classic library, with something in it.
        var classic: PinkhaApi? = try PinkhaApi(dbPath: world.database.path)
        _ = try classic?.createLeaf(title: "Seven years of notes")
        let store = PinkhaStore(api: try #require(classic))
        classic = nil
        #expect(store.leaves.map(\.titlePlain) == ["Seven years of notes"])
        let censusBefore = try #require(store.api).libraryCensus()

        // Into the vault: the classic connection closes first.
        store.disconnect()
        #expect(store.api == nil && store.leaves.isEmpty && store.vaultStatus == .classic)
        let before = try world.classicFingerprints()

        let registry = world.registry
        let record = try registry.pinkhaVault(iCloudAvailable: false)
        store.vaultOpener = { VaultOpener.open(key: $0, registry: registry) }
        store.connect(backend: .vault(key: record.key))
        #expect(store.vaultStatus == .opening)
        await waitUntilSettled(store)
        #expect(store.vaultStatus == .open(record))
        #expect(store.isVaultMode)
        #expect(store.api?.isVault() == true)
        #expect(store.leaves.isEmpty, "a new vault does not show the classic library")

        _ = try #require(store.api).createLeaf(title: "Written in the vault")
        store.load()
        #expect(store.leaves.map(\.titlePlain) == ["Written in the vault"])
        #expect(world.markdownFiles() == ["Written in the vault.md"])
        // Classic-only methods refuse on a vault, before touching anything.
        #expect(throws: PinkhaError.self) { _ = try store.api?.libraryCensus() }

        // Back to the classic library.
        store.disconnect()
        #expect(store.vaultStatus == .classic && store.leaves.isEmpty)
        #expect(try world.classicFingerprints() == before, "the vault session wrote nothing in the classic library")

        let reopened = try PinkhaApi(dbPath: world.database.path)
        #expect(try reopened.libraryCensus() == censusBefore)
        #expect(try reopened.listLeaves().map(\.titlePlain) == ["Seven years of notes"])
    }

    @Test func anUnreachableVaultShowsNothingAndCreatesNothing() async throws {
        let world = try World(); defer { world.cleanUp() }
        let store = PinkhaStore()
        let registry = world.registry
        store.vaultOpener = { VaultOpener.open(key: $0, registry: registry) }
        store.connect(backend: .vault(key: "a-key-nobody-registered"))
        await waitUntilSettled(store)
        guard case .unreachable(nil, .unknownVault) = store.vaultStatus else {
            Issue.record("expected unreachable, got \(store.vaultStatus)"); return
        }
        #expect(store.api == nil)
        #expect(store.leaves.isEmpty)
        #expect(store.launchVerdict == .vaultUnreachable(reason: "unknownVault"))
        #expect(!FileManager.default.fileExists(atPath: world.vault.path), "no empty vault in its place")
    }

    @Test func switchingAwayWhileAVaultOpensDropsIt() async throws {
        let world = try World(); defer { world.cleanUp() }
        let registry = world.registry
        let record = try registry.pinkhaVault(iCloudAvailable: false)
        let store = PinkhaStore()
        store.vaultOpener = { key in
            Thread.sleep(forTimeInterval: 0.3)
            return VaultOpener.open(key: key, registry: registry)
        }
        store.connect(backend: .vault(key: record.key))
        store.disconnect()
        try await Task.sleep(for: .seconds(1))
        #expect(store.api == nil, "a vault opened after the switch must not land in the store")
        #expect(store.vaultStatus == .classic)
    }

    @Test func aVaultOpensAgainWithItsIndex() async throws {
        let world = try World(); defer { world.cleanUp() }
        let registry = world.registry
        let record = try registry.pinkhaVault(iCloudAvailable: false)
        try FileManager.default.createDirectory(at: world.vault, withIntermediateDirectories: true)
        try Data("# From Obsidian\n\nHello.\n".utf8).write(to: world.vault.appendingPathComponent("From Obsidian.md"))

        let store = PinkhaStore()
        store.vaultOpener = { VaultOpener.open(key: $0, registry: registry) }
        store.connect(backend: .vault(key: record.key))
        await waitUntilSettled(store)
        #expect(store.leaves.map(\.titlePlain) == ["From Obsidian"])
        #expect(FileManager.default.fileExists(atPath: try registry.indexPath(for: record.key)))
        store.disconnect()

        store.connect(backend: .vault(key: record.key))
        await waitUntilSettled(store)
        #expect(store.leaves.map(\.titlePlain) == ["From Obsidian"])
        store.disconnect()
    }
}

/// Real bookmarks on a real folder. The simulator's sandbox needs no
/// security scope, so this proves the round trip of both kinds, not the
/// access after a relaunch: that is check D2, on the iPhone.
@Suite("Vault registry — real bookmarks")
struct RealBookmarkTests {

    @Test(arguments: [true, false])
    func bothBookmarkKindsResolveToAWritableFolder(minimal: Bool) throws {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-bookmark-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let system = SystemBookmarks()
        let data = try system.bookmark(for: folder, minimal: minimal)
        let resolved = try system.resolve(data)
        #expect(resolved.url.standardizedFileURL.resolvingSymlinksInPath().path
                == folder.standardizedFileURL.resolvingSymlinksInPath().path)
        let files = CoordinatedVaultFiles(root: resolved.url)
        try files.writeAtomic(path: "Note.md", contents: Data("ok".utf8), expectedFingerprint: nil)
        #expect(try files.read(path: "Note.md") == Data("ok".utf8))
    }

    @Test func aDeletedFolderIsNeverReportedAsOpen() throws {
        let base = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-bookmark-gone-\(UUID().uuidString)", isDirectory: true)
        let folder = base.appendingPathComponent("Notes", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: base) }
        let registry = VaultRegistry(
            supportDirectory: base.appendingPathComponent("Support", isDirectory: true),
            cachesDirectory: base.appendingPathComponent("Caches", isDirectory: true))
        let record = try registry.addPicked(url: folder)
        try FileManager.default.removeItem(at: folder)
        guard case .failure = registry.open(key: record.key) else {
            Issue.record("a deleted folder must not open"); return
        }
        #expect(!FileManager.default.fileExists(atPath: folder.path))
    }
}
