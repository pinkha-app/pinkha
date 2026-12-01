import Testing
import Foundation
@testable import PinkhaCore

// Le verdict décide si un lancement déclenche une alerte. Trop sensible, il
// crie au loup à chaque mise à jour ; pas assez, il laisse passer une
// quatrième perte en silence (PRO-146).
@Suite("Relevé au lancement — verdict")
struct LaunchCensusTests {

    private func disk(marker: Bool = true, dbExisted: Bool = true) -> DiskState {
        DiskState(databaseExisted: dbExisted, databaseBytes: dbExisted ? 2_560_000 : 0,
                  walBytes: 0, coverCount: 0, containerMarkerFound: marker)
    }

    private func record(leaves: UInt32, books: UInt32 = 0, compost: UInt32 = 0,
                        container: String = "A", marker: Bool = true) -> LaunchRecord {
        LaunchRecord(date: Date(timeIntervalSince1970: 1_764_000_000), containerID: container,
                     appBuild: "1.0+6", osVersion: "27.3", disk: disk(marker: marker),
                     liveLeaves: leaves, compostedLeaves: compost, liveBooks: books, liveShelves: 0)
    }

    @Test func noPreviousRecordIsAFirstLaunch() {
        #expect(LaunchCensus.evaluate(previous: nil, current: record(leaves: 0)) == .firstLaunch)
    }

    @Test func anOrdinaryLaunchIsNormal() {
        let v = LaunchCensus.evaluate(previous: record(leaves: 265), current: record(leaves: 266))
        #expect(v == .normal)
        #expect(!v.isAlarming)
    }

    /// Le cas du 2026-12-01 : 265 leaves au lancement précédent, zéro
    /// maintenant, et le conteneur vidé avec.
    @Test func aLibraryThatDropsToNothingHasVanished() {
        let before = record(leaves: 265, books: 7)
        let v = LaunchCensus.evaluate(previous: before,
                                      current: record(leaves: 0, container: "B", marker: false))
        #expect(v == .libraryVanished(previous: before))
        #expect(v.isAlarming)
    }

    /// Un vidage reste signalé même sur une bibliothèque déjà vide : on
    /// cherche le mécanisme, pas seulement ses dégâts.
    @Test func aMissingContainerMarkerIsAResetEvenWhenEmpty() {
        let before = record(leaves: 0)
        let v = LaunchCensus.evaluate(previous: before, current: record(leaves: 0, marker: false))
        #expect(v == .containerReset(previous: before))
    }

    /// L'utilisateur qui vide lui-même sa bibliothèque dans le compost ne
    /// déclenche pas d'alerte de perte… mais une bibliothèque qui n'a plus
    /// que du compost est vide à l'écran : la règle se fonde sur ce qu'on voit.
    @Test func compostAloneCountsAsEmpty() {
        #expect(record(leaves: 0, compost: 12).isEmpty)
        #expect(!record(leaves: 0, books: 1).isEmpty)
    }

    @Test func aRecordRoundTripsThroughJSON() throws {
        let r = record(leaves: 265, books: 7)
        let data = try LaunchCensus.encoder.encode(r)
        #expect(try LaunchCensus.decoder.decode(LaunchRecord.self, from: data) == r)
    }

    /// Le message part chez Sentry : des compteurs, jamais un titre.
    @Test func theSentryMessageCarriesCountsOnly() {
        let before = record(leaves: 265, books: 7)
        let msg = LaunchVerdict.libraryVanished(previous: before)
            .sentryMessage(current: record(leaves: 0, container: "B", marker: false))
        #expect(msg.contains("[libraryVanished]"))
        #expect(msg.contains("leaves=265"))
        #expect(msg.contains("marker=false"))
    }
}

@Suite("Relevé au lancement — disque")
struct LaunchCensusDiskTests {

    private func tempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("census_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    @Test func measuringAnEmptyFolderCreatesNothing() throws {
        let dir = try tempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let d = LaunchCensus.measureDisk(in: dir)
        #expect(!d.databaseExisted)
        #expect(!d.containerMarkerFound)
        #expect(try FileManager.default.contentsOfDirectory(atPath: dir.path).isEmpty)
    }

    @Test func theContainerMarkerIsStableOnceWritten() throws {
        let dir = try tempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let first = LaunchCensus.containerID(in: dir)
        #expect(LaunchCensus.measureDisk(in: dir).containerMarkerFound)
        #expect(LaunchCensus.containerID(in: dir) == first)
    }

    /// Le symptôme lui-même : marqueur effacé → nouvel identifiant.
    @Test func aWipedMarkerYieldsANewContainerID() throws {
        let dir = try tempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let first = LaunchCensus.containerID(in: dir)
        try FileManager.default.removeItem(at: dir.appendingPathComponent(LaunchCensus.markerName))
        #expect(!LaunchCensus.measureDisk(in: dir).containerMarkerFound)
        #expect(LaunchCensus.containerID(in: dir) != first)
    }

    @Test func coversAndSizesAreMeasured() throws {
        let dir = try tempDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        try Data(count: 4096).write(to: dir.appendingPathComponent("pinkha.db"))
        try Data(count: 100).write(to: dir.appendingPathComponent("pinkha.db-wal"))
        let covers = dir.appendingPathComponent("Covers", isDirectory: true)
        try FileManager.default.createDirectory(at: covers, withIntermediateDirectories: true)
        try Data().write(to: covers.appendingPathComponent("a.jpg"))
        try Data().write(to: covers.appendingPathComponent("b.jpg"))

        let d = LaunchCensus.measureDisk(in: dir)
        #expect(d.databaseExisted)
        #expect(d.databaseBytes == 4096)
        #expect(d.walBytes == 100)
        #expect(d.coverCount == 2)
    }
}

@Suite("Catalogue des instantanés — noms")
struct SnapshotCatalogNameTests {

    @Test func plainSnapshotNamesAreKept() {
        #expect(SnapshotCatalog.canonicalName("pinkha-20260902-170422.db") == "pinkha-20260902-170422.db")
    }

    /// Un instantané iCloud pas encore téléchargé peut apparaître sous sa
    /// forme fantôme : il doit rester restaurable.
    @Test func iCloudPlaceholdersMapToTheirRealName() {
        #expect(SnapshotCatalog.canonicalName(".pinkha-20260902-170422.db.icloud") == "pinkha-20260902-170422.db")
    }

    @Test func foreignFilesAreIgnored() {
        #expect(SnapshotCatalog.canonicalName("launches.jsonl") == nil)
        #expect(SnapshotCatalog.canonicalName("pinkha.db") == nil)
        #expect(SnapshotCatalog.canonicalName("pinkha-20260902-170422.db-wal") == nil)
    }

    @Test func theDateIsReadFromTheNameInUTC() throws {
        let date = try #require(SnapshotCatalog.date(fromName: "pinkha-20260902-170422.db"))
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = try #require(TimeZone(identifier: "UTC"))
        let c = utc.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        #expect([c.year, c.month, c.day, c.hour, c.minute, c.second] == [2026, 9, 2, 17, 4, 22])
    }

    @Test func safetyCopiesAreRecognised() {
        #expect(SnapshotCatalog.isSafetyCopy("pinkha-20261201-120000-before-restore.db"))
        #expect(SnapshotCatalog.isSafetyCopy("pinkha-20261201-120000-before-restore-2.db"))
        #expect(!SnapshotCatalog.isSafetyCopy("pinkha-20261201-120000.db"))
    }

    @Test func entriesAreListedNewestFirst() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("catalog_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        for name in ["pinkha-20260902-170422.db", "pinkha-20261106-134234.db", "notes.txt"] {
            try Data().write(to: dir.appendingPathComponent(name))
        }
        let names = SnapshotCatalog.entries(in: dir, inCloud: false).map(\.url.lastPathComponent)
        #expect(names == ["pinkha-20261106-134234.db", "pinkha-20260902-170422.db"])
    }
}
