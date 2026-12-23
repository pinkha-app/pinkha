import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The vault's safety net through the real FFI and the real
// `CoordinatedVaultFiles` (PHASE-2-VAULT-APP § 6.3, check D9 on the
// simulator side): a snapshot taken at the passage to the background, two
// leaves wiped from the folder, and « restore missing leaves » bringing them
// back byte for byte, touching nothing else.

private struct BackupWorld {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-vault-backup-\(UUID().uuidString)", isDirectory: true)
    var vault: URL { base.appendingPathComponent("Vault", isDirectory: true) }
    /// Beside the vault, as `Snapshots/Vault/<key>/` is in the app.
    var snapshots: URL { base.appendingPathComponent("Snapshots/Vault/test", isDirectory: true) }

    init() throws {
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(
            at: base.appendingPathComponent("Index"), withIntermediateDirectories: true)
    }

    func openApi() throws -> PinkhaApi {
        try PinkhaApi.openVault(
            files: CoordinatedVaultFiles(root: vault),
            indexPath: base.appendingPathComponent("Index/index.db").path,
            cacheDir: base.appendingPathComponent("Cache").path)
    }

    /// Every Markdown file of the vault, by its path in the vault.
    func markdown() throws -> [String: Data] {
        var files: [String: Data] = [:]
        let enumerator = FileManager.default.enumerator(at: vault, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "md", let path = VaultPaths.relative(url, under: vault) else { continue }
            files[path] = try Data(contentsOf: url)
        }
        return files
    }

    /// Gone from the folder the way iCloud deletes it everywhere: under
    /// coordination, from outside Pinkha.
    func wipe(_ path: String) {
        var error: NSError?
        NSFileCoordinator(filePresenter: nil).coordinate(
            writingItemAt: vault.appendingPathComponent(path), options: .forDeleting, error: &error
        ) { target in try? FileManager.default.removeItem(at: target) }
    }

    func backup(_ api: PinkhaApi) -> LiveVaultBackup {
        LiveVaultBackup(api: api, key: "test", root: vault, fixedFolder: snapshots)
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@MainActor
@Suite("Vault backup — snapshot, wipe, restore missing", .serialized)
struct VaultBackupIntegrationTests {

    private func fill(_ api: PinkhaApi) throws {
        for (title, text) in [("Morning", "Light through the blinds."),
                              ("Errands", "Bread, stamps, a lamp."),
                              ("Letter", "Dear Ruth, the garden is late this year."),
                              ("Ideas", "A shelf for every season.")] {
            let id = try api.createLeaf(title: title)
            let json = String(decoding: try JSONEncoder().encode(
                BlockContentFfi.text([InlineTextFfi(content: text, styles: [])])), as: UTF8.self)
            _ = try api.addBlock(leafId: id, blockContentJson: json)
        }
    }

    /// The background passage, with the app's cadence, into a folder beside
    /// the vault.
    private func snapshotAtBackground(_ api: PinkhaApi, _ world: BackupWorld) throws -> URL {
        let suite = "vault-backup-it-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let ran = LibrarySnapshots.runIfDue(
            series: .vault(key: "test"), now: Date(), defaults: defaults,
            destination: { (world.snapshots, false) },
            write: { _ = try api.snapshotVault(dir: $0.path, keep: LibrarySnapshots.keep) })
        #expect(ran)
        let written = try FileManager.default.contentsOfDirectory(atPath: world.snapshots.path)
        #expect(written.count == 1)
        let name = try #require(written.first)
        #expect(name.hasPrefix("vault-") && name.hasSuffix(".db"))
        #expect(!LibrarySnapshots.isInside(world.snapshots, world.vault), "snapshots live beside the vault")
        return world.snapshots.appendingPathComponent(name)
    }

    @Test func twoWipedLeavesComeBackByteForByteAndNothingElseIsTouched() async throws {
        let world = try BackupWorld(); defer { world.cleanUp() }
        let api = try world.openApi()
        try fill(api)
        let before = try world.markdown()
        #expect(before.count == 4)

        _ = try snapshotAtBackground(api, world)

        // Two leaves vanish; one that stays is edited elsewhere afterwards.
        let paths = before.keys.sorted()
        let wiped = Array(paths.prefix(2))
        let edited = paths[2]
        wiped.forEach(world.wipe)
        // Its front matter (and so its id) stays: the same leaf, newer text.
        let editedBytes = try #require(before[edited]) + Data("\nEdited on the Mac, not to be replaced.\n".utf8)
        try editedBytes.write(to: world.vault.appendingPathComponent(edited))
        _ = try api.refreshVault(paths: nil)
        #expect(try api.vaultCensus().liveLeaves == 2)

        // The screen, as the user goes through it.
        let model = VaultBackupModel(service: world.backup(api))
        await model.load()
        let snapshot = try #require(model.entries.first)
        guard case .holds(let census) = model.contents(of: snapshot) else {
            Issue.record("the snapshot should hold the four leaves: \(model.contents(of: snapshot))")
            return
        }
        #expect(census.census.liveLeaves == 4)
        #expect(model.askToRestore(snapshot))
        #expect(await model.restorePending())

        let restore = try #require(model.lastRestore)
        #expect(Set(restore.outcome.restored) == Set(wiped))
        #expect(restore.outcome.pathTaken.isEmpty)
        #expect(restore.outcome.damaged == 0)
        #expect(restore.outcome.alreadyPresent == 2)
        #expect(restore.outcome.census.liveLeaves == 4)

        let after = try world.markdown()
        for path in wiped {
            #expect(after[path] == before[path], "\(path) is back byte for byte")
        }
        #expect(after[edited] == editedBytes, "a file that is there is never replaced")
        #expect(after[paths[3]] == before[paths[3]])

        // The vault as it was before the restore: a snapshot in the list,
        // beside the vault, holding the two leaves that were left.
        let safety = URL(fileURLWithPath: restore.outcome.safetyCopyPath)
        #expect(safety.deletingLastPathComponent().standardizedFileURL == world.snapshots.standardizedFileURL)
        #expect(try api.inspectVaultSnapshot(path: safety.path).census.liveLeaves == 2)
        #expect(model.entries.contains { $0.isSafetyCopy })
    }

    /// Restoring twice writes nothing the second time.
    @Test func aSecondRestoreFindsNothingMissing() async throws {
        let world = try BackupWorld(); defer { world.cleanUp() }
        let api = try world.openApi()
        try fill(api)
        _ = try snapshotAtBackground(api, world)
        let model = VaultBackupModel(service: world.backup(api))
        await model.load()
        let snapshot = try #require(model.entries.first { !$0.isSafetyCopy })
        model.askToRestore(snapshot)
        #expect(await model.restorePending())
        #expect(model.lastRestore?.outcome.restored.isEmpty == true)
        #expect(model.lastRestore?.outcome.alreadyPresent == 4)
    }

    @Test func theExportIsAWholeSnapshotOfTheVault() async throws {
        let world = try BackupWorld(); defer { world.cleanUp() }
        let api = try world.openApi()
        try fill(api)
        let model = VaultBackupModel(service: world.backup(api))
        await model.export()
        let file = try #require(model.exported)
        #expect(!LibrarySnapshots.isInside(file, world.vault))
        #expect(try api.inspectVaultSnapshot(path: file.path).census.liveLeaves == 4)
        model.exportFinished()
        #expect(!FileManager.default.fileExists(atPath: file.path))
    }

    /// The classic library refuses a vault snapshot: the automatic run on
    /// the wrong backend writes nothing and remembers nothing.
    @Test func theVaultRunDoesNothingOnTheClassicLibrary() throws {
        let db = FileManager.default.temporaryDirectory.appendingPathComponent("classic-\(UUID().uuidString).db")
        defer { try? FileManager.default.removeItem(at: db) }
        let classic = try PinkhaApi(dbPath: db.path)
        #expect(!LibrarySnapshots.runVaultIfDue(api: classic, key: "test", vaultRoot: nil))
    }
}
