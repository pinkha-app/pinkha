import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The vault's Backup screen, without a vault: what it lists, what it offers
// to restore, and what it says afterwards (PHASE-2-VAULT-APP § 6.3).

private func census(leaves: UInt32 = 0, books: UInt32 = 0, shelves: UInt32 = 0,
                    files: UInt32 = 1) -> VaultSnapshotCensusFfi {
    VaultSnapshotCensusFfi(
        census: LibraryCensusFfi(liveLeaves: leaves, compostedLeaves: 0, liveBooks: books, liveShelves: shelves),
        files: files, withoutBytes: 0, bytes: 100, createdAt: "")
}

private func entry(_ name: String, inCloud: Bool = true) -> SnapshotEntry {
    SnapshotEntry(url: URL(fileURLWithPath: "/snapshots/\(name)"),
                  date: SnapshotCatalog.date(fromName: name, prefix: "vault-"),
                  inCloud: inCloud,
                  isSafetyCopy: SnapshotCatalog.isSafetyCopy(name))
}

private final class FakeVaultBackup: VaultBackupService, @unchecked Sendable {
    // `@unchecked`: the tests read and write it between awaits only.
    var listed: [SnapshotEntry]
    var censuses: [String: VaultSnapshotCensusFfi]
    var restoreError: Error?
    var restoredFrom: [SnapshotEntry] = []
    var exportFolder: URL?

    init(listed: [SnapshotEntry], censuses: [String: VaultSnapshotCensusFfi]) {
        self.listed = listed
        self.censuses = censuses
    }

    func snapshots() -> [SnapshotEntry] { listed }

    func inspect(_ entry: SnapshotEntry) throws -> VaultSnapshotCensusFfi {
        guard let census = censuses[entry.url.lastPathComponent] else { throw CocoaError(.fileReadCorruptFile) }
        return census
    }

    func restoreMissing(from entry: SnapshotEntry) throws -> VaultRestoreResult {
        if let restoreError { throw restoreError }
        restoredFrom.append(entry)
        let safety = "vault-20261216-120000-before-restore.db"
        listed.append(SnapshotEntry(url: URL(fileURLWithPath: "/snapshots/\(safety)"),
                                    date: SnapshotCatalog.date(fromName: safety, prefix: "vault-"),
                                    inCloud: true, isSafetyCopy: true))
        censuses[safety] = census(leaves: 1)
        return VaultRestoreResult(
            outcome: VaultRestoreOutcomeFfi(
                restored: ["Gone.md", "Lost.md"], pathTaken: ["Taken.md"], alreadyPresent: 3,
                withoutBytes: 0, damaged: 1,
                census: LibraryCensusFfi(liveLeaves: 3, compostedLeaves: 0, liveBooks: 0, liveShelves: 0),
                safetyCopyPath: "/snapshots/\(safety)"),
            safetyCopyInCloud: true)
    }

    func export(now: Date) throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("vault-export-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(LiveVaultBackup.exportName(now))
        FileManager.default.createFile(atPath: file.path, contents: Data("db".utf8))
        exportFolder = folder
        return file
    }

    var lastRun: Date? { nil }
    var lastRunWentToCloud: Bool { false }
}

@MainActor
@Suite("Vault backup — the screen's model")
struct VaultBackupModelTests {

    private func loaded() async -> (VaultBackupModel, FakeVaultBackup) {
        let fake = FakeVaultBackup(
            listed: [
                entry("vault-20261214-080000.db"),
                entry("vault-20261216-080000.db", inCloud: false),
                entry("vault-20261215-080000.db"),
                entry("vault-20261213-080000.db"),
                entry("vault-20261212-080000.db"),
            ],
            censuses: [
                "vault-20261216-080000.db": census(),                       // wiped: empty
                "vault-20261215-080000.db": census(leaves: 12, books: 2),
                "vault-20261214-080000.db": census(leaves: 4, files: 0),   // names only
                "vault-20261212-080000.db": census(shelves: 1),
                // 20261213: unreadable
            ])
        let model = VaultBackupModel(service: fake)
        await model.load()
        return (model, fake)
    }

    @Test func snapshotsAreListedNewestFirstAcrossICloudAndThisDevice() async {
        let (model, _) = await loaded()
        #expect(!model.loading)
        #expect(model.entries.map(\.url.lastPathComponent) == [
            "vault-20261216-080000.db", "vault-20261215-080000.db", "vault-20261214-080000.db",
            "vault-20261213-080000.db", "vault-20261212-080000.db",
        ])
    }

    @Test func eachSnapshotSaysWhatItHolds() async {
        let (model, _) = await loaded()
        let contents = model.entries.map { model.contents(of: $0) }
        #expect(contents[0] == .empty)
        #expect(contents[1] == .holds(census(leaves: 12, books: 2)))
        #expect(contents[2] == .holds(census(leaves: 4, files: 0)))
        #expect(contents[3] == .unreadable)
        #expect(contents[4] == .holds(census(shelves: 1)))
    }

    /// The newest snapshots after a wipe are empty: offering them would
    /// « restore » nothing and look like it worked.
    @Test func onlyASnapshotWithContentAndBytesIsOffered() async {
        let (model, _) = await loaded()
        let offered = model.entries.map { model.askToRestore($0) }
        #expect(offered == [false, true, false, false, true])
    }

    @Test func notYetReadIsNotOffered() {
        let model = VaultBackupModel(service: FakeVaultBackup(listed: [], censuses: [:]))
        #expect(model.contents(of: entry("vault-20261216-080000.db")) == .reading)
        #expect(!model.askToRestore(entry("vault-20261216-080000.db")))
        #expect(model.pending == nil)
    }

    @Test func aConfirmedRestoreReportsItsCountsAndTheSafetyCopyJoinsTheList() async throws {
        let (model, fake) = await loaded()
        let chosen = model.entries[1]
        #expect(model.askToRestore(chosen))
        #expect(model.pending == chosen)

        #expect(await model.restorePending())
        #expect(model.pending == nil)
        #expect(!model.restoring)
        #expect(fake.restoredFrom == [chosen])
        let restore = try #require(model.lastRestore)
        #expect(restore.outcome.restored == ["Gone.md", "Lost.md"])
        #expect(restore.outcome.pathTaken == ["Taken.md"])
        #expect(restore.outcome.alreadyPresent == 3)
        #expect(restore.outcome.damaged == 1)
        #expect(restore.safetyCopyName == "vault-20261216-120000-before-restore.db")
        #expect(restore.safetyCopyInCloud)
        #expect(model.entries.first?.isSafetyCopy == true, "the safety copy is the newest snapshot")
    }

    @Test func aFailedRestoreSaysWhy() async {
        let (model, fake) = await loaded()
        fake.restoreError = PinkhaError.Storage(detail: "the snapshot is not a vault snapshot")
        model.askToRestore(model.entries[1])
        #expect(await model.restorePending() == false)
        #expect(model.failure == "the snapshot is not a vault snapshot")
        #expect(model.lastRestore == nil)
    }

    @Test func noFolderOutsideTheVaultIsSaidPlainly() {
        #expect(VaultBackupModel.message(for: VaultBackupError.noFolderOutsideTheVault).contains("nothing was restored"))
    }

    @Test func withoutAConfirmationNothingIsRestored() async {
        let (model, fake) = await loaded()
        #expect(await model.restorePending() == false)
        #expect(fake.restoredFrom.isEmpty)
    }

    @Test func theExportGoesToTheShareSheetAndItsFolderIsRemovedAfterwards() async throws {
        let (model, fake) = await loaded()
        await model.export(now: Date(timeIntervalSince1970: 0))
        let file = try #require(model.exported)
        #expect(file.lastPathComponent == "vault-19700101-000000.db")
        #expect(FileManager.default.fileExists(atPath: file.path))

        model.exportFinished()
        #expect(model.exported == nil)
        #expect(!FileManager.default.fileExists(atPath: try #require(fake.exportFolder).path))
    }
}
