import Testing
import Foundation
@testable import PinkhaCore

// The vault's automatic snapshots (PHASE-2-VAULT-APP § 6.3): their own
// series beside the classic one, the classic cadence, and a folder that is
// never inside the vault they protect.
@Suite("Vault snapshots — series, cadence, destination")
struct VaultSnapshotsTests {

    private let now = Date(timeIntervalSince1970: 1_781_600_000)

    private func freshDefaults() -> UserDefaults {
        let suite = "vault-snapshots-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    private func temporaryFolder() throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("vault-snap-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    // MARK: Prepared destination

    /// Resolved when the vault opened, used by the background passage: but
    /// only for the series and the root it was chosen for (§ 7.3).
    @Test func aPreparedDestinationServesOnlyItsSeriesAndRoot() {
        let prepared = PreparedDestinations()
        let series = SnapshotSeries.vault(key: "A")
        let root = URL(fileURLWithPath: "/vaults/A", isDirectory: true)
        let folder = URL(fileURLWithPath: "/snapshots/Vault/A", isDirectory: true)
        #expect(prepared.destination(for: series, root: root) == nil, "nothing prepared yet")

        prepared.remember((folder, true), for: series, root: root)
        let found = prepared.destination(for: series, root: URL(fileURLWithPath: "/vaults/./A"))
        #expect(found?.url == folder)
        #expect(found?.dansICloud == true)
        #expect(prepared.destination(for: .vault(key: "B"), root: root) == nil, "another vault")
        #expect(prepared.destination(for: series, root: URL(fileURLWithPath: "/vaults/B")) == nil,
                "the vault moved: chosen again")

        // Resolved again with no folder outside the vault: forgotten.
        prepared.remember(nil, for: series, root: root)
        #expect(prepared.destination(for: series, root: root) == nil)
    }

    // MARK: Series

    @Test func aVaultSeriesHasItsOwnFolderAndPrefix() {
        let series = SnapshotSeries.vault(key: "A1B2")
        #expect(series.filePrefix == "vault-")
        #expect(series.folderComponents == ["Vault", "A1B2"])
        #expect(SnapshotSeries.classic.filePrefix == "pinkha-")
        #expect(SnapshotSeries.classic.folderComponents == [])
    }

    /// Renaming the classic keys would make every installed app snapshot
    /// at once and forget its « last backup ».
    @Test func theClassicSeriesKeepsItsKeys() {
        #expect(SnapshotSeries.classic.lastRunDefaultsKey == "pinkha.snapshot.lastRun")
        #expect(SnapshotSeries.classic.wentToCloudDefaultsKey == "pinkha.snapshot.lastWentToCloud")
    }

    @Test func eachVaultRemembersItsOwnCadence() {
        #expect(SnapshotSeries.vault(key: "a").lastRunDefaultsKey != SnapshotSeries.vault(key: "b").lastRunDefaultsKey)
        #expect(SnapshotSeries.vault(key: "a").lastRunDefaultsKey != SnapshotSeries.classic.lastRunDefaultsKey)
    }

    @Test(arguments: ["", ".", "..", "a/b", "../x"])
    func aKeyThatIsNotOneFolderNameHasNoFolder(key: String) {
        #expect(SnapshotSeries.vault(key: key).folderComponents == nil)
    }

    // MARK: Cadence

    @Test func theFirstPassageWritesAndIsRemembered() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        var written: [URL] = []
        let ran = LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: now, defaults: defaults,
                                            destination: { (dir, true) }, write: { written.append($0) })
        #expect(ran)
        #expect(written == [dir])
        #expect(defaults.object(forKey: SnapshotSeries.vault(key: "k").lastRunDefaultsKey) as? Date == now)
        #expect(defaults.bool(forKey: SnapshotSeries.vault(key: "k").wentToCloudDefaultsKey))
    }

    @Test func notAgainBeforeSixHours() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        var writes = 0
        let run: (Date) -> Bool = { date in
            LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: date, defaults: defaults,
                                      destination: { (dir, true) }, write: { _ in writes += 1 })
        }
        #expect(run(now))
        #expect(!run(now.addingTimeInterval(3600)))
        #expect(run(now.addingTimeInterval(LibrarySnapshots.interval)))
        #expect(writes == 2)
    }

    /// Two vaults, or a vault and the classic library: one being saved
    /// does not make the other wait.
    @Test func anotherSeriesIsNotHeldBack() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        for series in [SnapshotSeries.vault(key: "a"), .vault(key: "b"), .classic] {
            #expect(LibrarySnapshots.runIfDue(series: series, now: now, defaults: defaults,
                                              destination: { (dir, true) }, write: { _ in }))
        }
    }

    /// A read cancelled by the suspension makes Rust throw and write
    /// nothing: the snapshot must not count as taken.
    @Test func aFailedSnapshotIsNotRememberedSoTheNextPassageTriesAgain() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        let failed = LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: now, defaults: defaults,
                                               destination: { (dir, true) },
                                               write: { _ in throw CocoaError(.userCancelled) })
        #expect(!failed)
        #expect(defaults.object(forKey: SnapshotSeries.vault(key: "k").lastRunDefaultsKey) == nil)
        #expect(LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: now.addingTimeInterval(60),
                                          defaults: defaults, destination: { (dir, true) }, write: { _ in }))
    }

    @Test func noFolderOutsideTheVaultWritesNothing() {
        let defaults = freshDefaults()
        var writes = 0
        let ran = LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: now, defaults: defaults,
                                            destination: { nil }, write: { _ in writes += 1 })
        #expect(!ran)
        #expect(writes == 0)
    }

    /// Kept on this device while iCloud was meant: tried again soon.
    @Test func aLocalSnapshotIsRetriedSooner() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        #expect(LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: now, defaults: defaults,
                                          destination: { (dir, false) }, write: { _ in }))
        let later = now.addingTimeInterval(LibrarySnapshots.retryInterval)
        #expect(LibrarySnapshots.runIfDue(series: .vault(key: "k"), now: later, defaults: defaults,
                                          destination: { (dir, true) }, write: { _ in }))
    }

    @Test func coversAreMirroredOnlyAfterAnICloudWrite() throws {
        let defaults = freshDefaults()
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        var mirrored = 0
        _ = LibrarySnapshots.runIfDue(series: .classic, now: now, defaults: defaults,
                                      destination: { (dir, false) }, write: { _ in },
                                      afterCloudWrite: { mirrored += 1 })
        #expect(mirrored == 0)
    }

    // MARK: Destination — never inside the vault

    @Test func iCloudFirstWhenItIsOutsideTheVault() throws {
        let base = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: base) }
        let vault = base.appendingPathComponent("Documents/Library", isDirectory: true)
        let cloud = base.appendingPathComponent("Documents/Snapshots/Vault/k", isDirectory: true)
        let local = base.appendingPathComponent("Support/Snapshots/Vault/k", isDirectory: true)
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        let chosen = LibrarySnapshots.choose(cloud: { cloud }, local: { local }, outside: vault)
        #expect(chosen?.url == cloud)
        #expect(chosen?.dansICloud == true)
    }

    /// A vault picked at the container's `Documents/` would hold the iCloud
    /// snapshot folder: the snapshots go to this device instead.
    @Test func aSnapshotFolderInsideTheVaultFallsBackToThisDevice() throws {
        let base = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: base) }
        let vault = base.appendingPathComponent("Documents", isDirectory: true)
        let cloud = vault.appendingPathComponent("Snapshots/Vault/k", isDirectory: true)
        let local = base.appendingPathComponent("Support/Snapshots/Vault/k", isDirectory: true)
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        let chosen = LibrarySnapshots.choose(cloud: { cloud }, local: { local }, outside: vault)
        #expect(chosen?.url == local)
        #expect(chosen?.dansICloud == false)
    }

    @Test func nowhereOutsideTheVaultIsNoDestination() throws {
        let vault = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: vault) }
        let chosen = LibrarySnapshots.choose(
            cloud: { vault.appendingPathComponent("a") },
            local: { vault.appendingPathComponent("b") },
            outside: vault)
        #expect(chosen == nil)
    }

    @Test func aSymbolicLinkIntoTheVaultIsInside() throws {
        let base = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: base) }
        let vault = base.appendingPathComponent("Vault", isDirectory: true)
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        let link = base.appendingPathComponent("Link")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: vault)
        #expect(LibrarySnapshots.isInside(link.appendingPathComponent("Snapshots"), vault))
        #expect(!LibrarySnapshots.isInside(base.appendingPathComponent("Elsewhere"), vault))
        #expect(!LibrarySnapshots.isInside(vault, nil))
    }

    // MARK: Catalogue

    @Test func theCatalogueReadsVaultNamesAndTheirICloudPlaceholders() {
        #expect(SnapshotCatalog.canonicalName("vault-20261216-090000.db", prefix: "vault-") == "vault-20261216-090000.db")
        #expect(SnapshotCatalog.canonicalName(".vault-20261216-090000.db.icloud", prefix: "vault-") == "vault-20261216-090000.db")
        #expect(SnapshotCatalog.canonicalName("pinkha-20261216-090000.db", prefix: "vault-") == nil)
        // The classic catalogue never lists a vault snapshot.
        #expect(SnapshotCatalog.canonicalName("vault-20261216-090000.db") == nil)
    }

    @Test func aVaultSnapshotIsDatedByItsName() throws {
        let date = try #require(SnapshotCatalog.date(fromName: "vault-20261216-093015.db", prefix: "vault-"))
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        #expect([parts.year, parts.month, parts.day, parts.hour, parts.minute, parts.second] == [2026, 12, 16, 9, 30, 15])
    }

    @Test func theFolderListsOnlyItsSeries() throws {
        let dir = try temporaryFolder(); defer { try? FileManager.default.removeItem(at: dir) }
        for name in ["vault-20261215-080000.db", "vault-20261216-080000-before-restore.db",
                     "pinkha-20261216-080000.db", "notes.md"] {
            FileManager.default.createFile(atPath: dir.appendingPathComponent(name).path, contents: Data())
        }
        let entries = SnapshotCatalog.entries(in: dir, inCloud: false, prefix: "vault-")
        #expect(entries.map(\.url.lastPathComponent) == ["vault-20261216-080000-before-restore.db",
                                                         "vault-20261215-080000.db"])
        #expect(entries.map(\.isSafetyCopy) == [true, false])
    }

    /// Put back in the snapshot folder, an export is one more snapshot.
    @Test func anExportIsNamedLikeASnapshot() {
        let name = LiveVaultBackup.exportName(Date(timeIntervalSince1970: 0))
        #expect(name == "vault-19700101-000000.db")
        #expect(SnapshotCatalog.canonicalName(name, prefix: "vault-") == name)
    }
}
