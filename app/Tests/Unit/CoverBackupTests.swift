import Testing
import Foundation
@testable import PinkhaCore

// Les couvertures sont désignées par leur nom de fichier dans la base : la
// sauvegarde doit donc remettre exactement le bon fichier au bon nom, ne
// jamais écraser une couverture plus récente, et ne jamais rien effacer
// côté iCloud (PRO-147).
@Suite("Couvertures — sauvegarde et restauration")
struct CoverBackupTests {

    private func tempDir(_ tag: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("covers_\(tag)_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func write(_ text: String, _ name: String, in dir: URL) throws {
        try Data(text.utf8).write(to: dir.appendingPathComponent(name))
    }

    private func read(_ name: String, in dir: URL) -> String? {
        (try? Data(contentsOf: dir.appendingPathComponent(name))).flatMap { String(data: $0, encoding: .utf8) }
    }

    @Test func imageNamesAndICloudPlaceholdersAreRecognised() {
        #expect(CoverBackup.canonicalName("f30c129e.jpg") == "f30c129e.jpg")
        #expect(CoverBackup.canonicalName(".f30c129e.jpg.icloud") == "f30c129e.jpg")
        #expect(CoverBackup.canonicalName("a.HEIC") == "a.HEIC")
        #expect(CoverBackup.canonicalName(".DS_Store") == nil)
        #expect(CoverBackup.canonicalName("pinkha-20261201-112225.db") == nil)
    }

    @Test func mirroringCopiesOnlyWhatIsNewOrChanged() throws {
        let (local, cloud) = (try tempDir("local"), try tempDir("cloud"))
        defer { for d in [local, cloud] { try? FileManager.default.removeItem(at: d) } }
        try write("a", "a.jpg", in: local)
        try write("b", "b.jpg", in: local)

        #expect(CoverBackup.mirror(from: local, to: cloud) == .init(copied: 2, alreadyThere: 0, failed: 0))
        // Second passage : rien de neuf, rien à copier.
        #expect(CoverBackup.mirror(from: local, to: cloud) == .init(copied: 0, alreadyThere: 2, failed: 0))

        // Une couverture remplacée garde son nom : elle doit repartir.
        try write("a, but a new picture", "a.jpg", in: local)
        #expect(CoverBackup.mirror(from: local, to: cloud).copied == 1)
        #expect(read("a.jpg", in: cloud) == "a, but a new picture")
    }

    @Test func mirroringNeverDeletesFromTheCloud() throws {
        let (local, cloud) = (try tempDir("local"), try tempDir("cloud"))
        defer { for d in [local, cloud] { try? FileManager.default.removeItem(at: d) } }
        try write("old", "gone-from-device.jpg", in: cloud)
        CoverBackup.mirror(from: local, to: cloud)
        #expect(read("gone-from-device.jpg", in: cloud) == "old")
    }

    /// Le cas du 2026-12-01 : l'appareil a perdu toutes ses couvertures,
    /// iCloud les a ; la restauration les ramène sous le même nom.
    @Test func restoringBringsBackWhatIsMissing() throws {
        let (local, cloud) = (try tempDir("local"), try tempDir("cloud"))
        defer { for d in [local, cloud] { try? FileManager.default.removeItem(at: d) } }
        try write("x", "x.jpg", in: cloud)
        try write("y", "y.png", in: cloud)

        let out = CoverBackup.restoreMissing(from: cloud, to: local)
        #expect(out == .init(copied: 2, alreadyThere: 0, failed: 0))
        #expect(read("x.jpg", in: local) == "x")
        #expect(read("y.png", in: local) == "y")
    }

    /// Une couverture déjà présente sur l'appareil est la plus récente
    /// qu'on connaisse : la restauration ne la remplace pas.
    @Test func restoringNeverOverwritesACoverOnTheDevice() throws {
        let (local, cloud) = (try tempDir("local"), try tempDir("cloud"))
        defer { for d in [local, cloud] { try? FileManager.default.removeItem(at: d) } }
        try write("older, from the backup", "x.jpg", in: cloud)
        try write("newer, on the device", "x.jpg", in: local)

        let out = CoverBackup.restoreMissing(from: cloud, to: local)
        #expect(out == .init(copied: 0, alreadyThere: 1, failed: 0))
        #expect(read("x.jpg", in: local) == "newer, on the device")
    }

    @Test func restoringCreatesTheCoversFolderIfTheWipeTookIt() throws {
        let cloud = try tempDir("cloud")
        let local = FileManager.default.temporaryDirectory
            .appendingPathComponent("covers_absent_\(UUID().uuidString)", isDirectory: true)
        defer { for d in [local, cloud] { try? FileManager.default.removeItem(at: d) } }
        try write("x", "x.jpg", in: cloud)

        #expect(CoverBackup.restoreMissing(from: cloud, to: local).copied == 1)
    }
}
