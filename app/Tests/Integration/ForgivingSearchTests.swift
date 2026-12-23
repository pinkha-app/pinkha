import Testing
import Foundation
import PinkhaFFI

@Suite("Search — forgiving matching through the FFI")
struct ForgivingSearchTests {

    @Test func davoirFindsDApostropheAvoirAndPointsAtIt() throws {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_fold_\(UUID().uuidString).db")
        defer { try? FileManager.default.removeItem(at: db) }
        let api = try PinkhaApi(dbPath: db.path)
        let leaf = try api.createLeaf(title: "Journal")
        _ = try api.addBlock(
            leafId: leaf,
            blockContentJson: #"{"Text":[{"content":"Au lieu d’avoir peur, il a passé l’été à prier.","styles":[]}]}"#
        )

        let hit = try #require(try api.superSearch(query: "davoir").leavesByContent.first)
        let scalars = Array(hit.snippet.unicodeScalars)
        let span = String(String.UnicodeScalarView(
            scalars[Int(hit.matchStart)..<Int(hit.matchStart + hit.matchLen)]))
        #expect(span == "d’avoir")
    }
}
