import Testing
import Foundation
import PinkhaFFI
import PinkhaCore

@Suite("Sharing a leaf — export from one library, open in another")
struct LeafSharingIntegrationTests {

    private func makeApi() throws -> (PinkhaApi, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_share_\(UUID().uuidString).db")
        return (try PinkhaApi(dbPath: db.path), db)
    }

    @Test func aSharedLeafArrivesAsACopyInAnotherLibrary() throws {
        let (sender, senderDb) = try makeApi()
        let (recipient, recipientDb) = try makeApi()
        defer {
            for db in [senderDb, recipientDb] {
                try? FileManager.default.removeItem(at: db)
            }
        }
        let leafId = try sender.createLeaf(title: "Tarte tatin")
        _ = try sender.addBlock(
            leafId: leafId,
            blockContentJson: #"{"Text":[{"content":"Caramelise the apples","styles":[]}]}"#
        )

        let file = try LeafSharing.makeBundle(api: sender, leafId: leafId, title: "Tarte tatin").file
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        #expect(file.lastPathComponent == "Tarte tatin.pinkha")

        let copyId = try LeafSharing.importBundle(api: recipient, from: file)
        #expect(copyId != leafId)
        let json = try recipient.getLeafJson(id: copyId)
        #expect(json.contains("Tarte tatin"))
        #expect(json.contains("Caramelise the apples"))
    }

    @Test func markdownCarriesTheText() throws {
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        let leafId = try api.createLeaf(title: "Groceries")
        _ = try api.addBlock(
            leafId: leafId,
            blockContentJson: #"{"Todo":{"text":[{"content":"Apples","styles":[]}],"done":false}}"#
        )
        let md = try api.exportLeafMarkdown(leafId: leafId)
        #expect(md == "# Groceries\n\n- [ ] Apples\n")
    }
}
