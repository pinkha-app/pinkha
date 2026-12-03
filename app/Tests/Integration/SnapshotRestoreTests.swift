import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// La restauration de bout en bout, à travers la vraie FFI et une vraie base
// sur disque : c'est le chemin qui remplace les copies `devicectl` dans le
// conteneur (PRO-146). Il doit marcher du premier coup le jour où on en a
// besoin, donc il est éprouvé ici.
@Suite("Restauration d'un instantané — de bout en bout")
struct SnapshotRestoreTests {

    private func tempURL(_ tag: String, dir: Bool = false) -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("\(tag)_\(UUID().uuidString)\(dir ? "" : ".db")", isDirectory: dir)
    }

    @Test func aWipedLibraryComesBackFromItsSnapshot() throws {
        let snaps = tempURL("snaps", dir: true)
        let safety = tempURL("safety", dir: true)
        let dbURL = tempURL("live")
        defer {
            for u in [snaps, safety, dbURL] { try? FileManager.default.removeItem(at: u) }
        }

        // La bibliothèque saine, et son instantané automatique.
        let api = try PinkhaApi(dbPath: dbURL.path)
        _ = try api.createLeaf(title: "Seven years of writing")
        _ = try api.createBook(title: "Reading list")
        _ = try api.snapshotLibrary(dir: snaps.path, keep: 7)

        // L'effacement.
        _ = try api.deleteAllLeaves()
        #expect(try api.libraryCensus().liveLeaves == 0)

        // Le catalogue la retrouve, l'inspection dit ce qu'elle contient.
        let entry = try #require(SnapshotCatalog.entries(in: snaps, inCloud: false).first)
        let inside = try SnapshotCatalog.withLocalFile(entry) { try api.inspectSnapshot(path: $0.path) }
        #expect(inside.liveLeaves == 1)

        // Et la restauration la ramène.
        let out = try SnapshotCatalog.withLocalFile(entry) {
            try api.restoreLibrary(sourcePath: $0.path, safetyDir: safety.path)
        }
        #expect(out.census.liveLeaves == 1)
        #expect(out.census.liveBooks == 1)
        #expect(try api.listLeaves().map(\.titlePlain) == ["Seven years of writing"])
        #expect(FileManager.default.fileExists(atPath: out.safetyCopyPath))
    }

    @Test func aDamagedFileIsRefusedAndTheLibraryIsUntouched() throws {
        let bad = tempURL("bad")
        let safety = tempURL("safety", dir: true)
        let dbURL = tempURL("live")
        defer {
            for u in [bad, safety, dbURL] { try? FileManager.default.removeItem(at: u) }
        }
        try Data("not a database".utf8).write(to: bad)
        let api = try PinkhaApi(dbPath: dbURL.path)
        _ = try api.createLeaf(title: "Still here")

        #expect(throws: PinkhaError.self) {
            try api.restoreLibrary(sourcePath: bad.path, safetyDir: safety.path)
        }
        #expect(try api.libraryCensus().liveLeaves == 1)
    }

    /// Le relevé mesure le disque AVANT l'ouverture : une base absente doit
    /// être vue absente, pas recréée vide puis mesurée.
    @Test func theDiskIsMeasuredBeforeTheDatabaseIsCreated() throws {
        let dir = tempURL("container", dir: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let before = LaunchCensus.measureDisk(in: dir)
        _ = try PinkhaApi(dbPath: dir.appendingPathComponent("pinkha.db").path)
        let after = LaunchCensus.measureDisk(in: dir)

        #expect(!before.databaseExisted)
        #expect(after.databaseExisted)
    }
}
