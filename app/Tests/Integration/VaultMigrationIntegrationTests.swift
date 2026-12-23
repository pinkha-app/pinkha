import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The migration of the classic library into a vault through the real FFI,
// the real `CoordinatedVaultFiles` and a registry in temporary folders
// (PINKHA-CLOUD § 4): a clean report, a destination that then says
// « migrated », and a vault that opens with the same index path and shows
// the same leaves. The app's own folders are never touched.

private struct MigrationWorld {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-migration-\(UUID().uuidString)", isDirectory: true)
    var database: URL { base.appendingPathComponent("Classic/pinkha.db") }
    var vault: URL { base.appendingPathComponent("Vault", isDirectory: true) }
    var snapshots: URL { base.appendingPathComponent("Snapshots", isDirectory: true) }
    var covers: URL { base.appendingPathComponent("Covers", isDirectory: true) }
    var images: URL { base.appendingPathComponent("Images", isDirectory: true) }

    var registry: VaultRegistry {
        let vault = self.vault
        return VaultRegistry(
            supportDirectory: base.appendingPathComponent("Support/Vaults", isDirectory: true),
            cachesDirectory: base.appendingPathComponent("Caches/Vaults", isDirectory: true),
            pinkhaRoot: { _ in vault })
    }

    init() throws {
        for dir in [database.deletingLastPathComponent(), snapshots, covers, images] {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
    }

    func service(_ api: PinkhaApi) -> LiveVaultMigration {
        let registry = registry
        return LiveVaultMigration(
            api: api, registry: { registry }, iCloudAvailable: { false },
            fixedFolders: (snapshot: snapshots, covers: covers, images: images))
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@MainActor
@Suite("Vault migration — classic library into files", .serialized)
struct VaultMigrationIntegrationTests {

    private func fill(_ api: PinkhaApi) throws {
        let shelf = try api.createShelf(name: "Seasons", parentId: nil)
        for (title, text) in [("Morning", "Light through the blinds."),
                              ("Letter", "Dear Ruth, the garden is late this year.")] {
            let id = try api.createLeaf(title: title)
            let json = String(decoding: try JSONEncoder().encode(
                BlockContentFfi.text([InlineTextFfi(content: text, styles: [])])), as: UTF8.self)
            _ = try api.addBlock(leafId: id, blockContentJson: json)
            if title == "Letter" { try api.moveLeafToShelf(leafId: id, shelfId: shelf.id) }
        }
    }

    @Test func aClassicLibraryConvertsCleanlyAndTheVaultOpensWithIt() async throws {
        let world = try MigrationWorld(); defer { world.cleanUp() }
        let classic = try PinkhaApi(dbPath: world.database.path)
        try fill(classic)
        let censusBefore = try classic.libraryCensus()
        let service = world.service(classic)

        let model = VaultMigrationModel(service: service)
        await model.check()
        #expect(model.phase == .available(continuing: false), "Pinkha's folder does not exist yet: empty")
        #expect(!FileManager.default.fileExists(atPath: world.vault.path), "looking creates nothing")

        #expect(model.askToMigrate())
        await model.migrate()
        guard let report = model.report else {
            Issue.record("expected a report, got \(model.phase)")
            return
        }
        #expect(report.clean, "\(report.text)")
        #expect(report.mismatches.isEmpty)
        #expect(report.source.liveLeaves == 2 && report.vault.liveLeaves == 2)
        #expect(report.source.liveShelves == 1 && report.vault.liveShelves == 1)
        #expect(!report.text.isEmpty)
        let destination = try #require(model.destination)
        #expect(model.switchTarget == .vault(key: destination.key))

        // The snapshot was taken first, outside the vault.
        let snapshots = try FileManager.default.contentsOfDirectory(atPath: world.snapshots.path)
        #expect(!snapshots.isEmpty)
        #expect(report.snapshotPath.hasPrefix(world.snapshots.path)
                || report.snapshotPath.hasPrefix(world.snapshots.resolvingSymlinksInPath().path))

        // The destination now says so, and the migration is not offered again.
        #expect(try service.state(of: destination) == .migrated)
        await model.check()
        #expect(model.phase == .unavailable(.alreadyMigrated))

        // The classic library was read, never written.
        #expect(try classic.libraryCensus() == censusBefore)
        #expect(Set(try classic.listLeaves().map(\.titlePlain)) == ["Morning", "Letter"])

        // The app opens the vault from its key, with the same index path.
        let registry = world.registry
        let store = PinkhaStore()
        store.vaultOpener = { VaultOpener.open(key: $0, registry: registry) }
        store.connect(backend: .vault(key: destination.key))
        let clock = ContinuousClock()
        let deadline = clock.now + .seconds(15)
        while store.vaultStatus == .opening, clock.now < deadline {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(store.vaultStatus == .open(destination))
        #expect(Set(store.allLeaves.map(\.titlePlain)) == ["Morning", "Letter"])
        #expect(store.shelves.map(\.name) == ["Seasons"])
        store.disconnect()
    }

    @Test func aFolderHoldingOtherFilesIsRefused() async throws {
        let world = try MigrationWorld(); defer { world.cleanUp() }
        try FileManager.default.createDirectory(at: world.vault, withIntermediateDirectories: true)
        try Data("# Someone else's\n".utf8).write(to: world.vault.appendingPathComponent("Theirs.md"))
        let classic = try PinkhaApi(dbPath: world.database.path)
        try fill(classic)

        let model = VaultMigrationModel(service: world.service(classic))
        await model.check()
        #expect(model.phase == .unavailable(.notEmpty))
        await model.migrate()
        #expect(model.report == nil)
        #expect(try FileManager.default.contentsOfDirectory(atPath: world.vault.path) == ["Theirs.md"])
    }

    @Test func anObsidianVaultWithOnlyItsSettingsIsAccepted() async throws {
        let world = try MigrationWorld(); defer { world.cleanUp() }
        let obsidian = world.vault.appendingPathComponent(".obsidian", isDirectory: true)
        try FileManager.default.createDirectory(at: obsidian, withIntermediateDirectories: true)
        try Data("{}".utf8).write(to: obsidian.appendingPathComponent("app.json"))
        let classic = try PinkhaApi(dbPath: world.database.path)
        try fill(classic)

        let model = VaultMigrationModel(service: world.service(classic))
        await model.check()
        #expect(model.phase == .available(continuing: false))
        await model.migrate()
        #expect(model.report?.clean == true)
        // Obsidian's settings are left alone.
        #expect(try Data(contentsOf: obsidian.appendingPathComponent("app.json")) == Data("{}".utf8))
    }
}
