import Foundation
import Testing
import ImportFeature

@Suite("Finding Bear's database")
struct BearDatabaseTests {
    private func folder(containing path: String?) throws -> URL {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        if let path {
            let file = root.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data().write(to: file)
        }
        return root
    }

    @Test("It is found in the folder that was picked")
    func inThePickedFolder() throws {
        let root = try folder(containing: "database.sqlite")
        #expect(BearDatabase.url(in: root) == root.appendingPathComponent("database.sqlite"))
    }

    @Test("Picking the folder above “Application Data” works too")
    func oneLevelUp() throws {
        let root = try folder(containing: "Application Data/database.sqlite")
        #expect(BearDatabase.url(in: root)?.path.hasSuffix("Application Data/database.sqlite") == true)
    }

    @Test("A folder without it gives nothing")
    func elsewhere() throws {
        #expect(BearDatabase.url(in: try folder(containing: "book.sqlite")) == nil)
        #expect(BearDatabase.url(in: try folder(containing: nil)) == nil)
    }
}
