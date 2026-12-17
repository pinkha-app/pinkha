import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import BookFeature
@testable import LeafFeature
@testable import Pinkha

/// #526: a row opens its leaf however it was bound — the book screen reads
/// the leaf Rust resolved (`Book::row_leaf`), not the page-link cell alone.
@MainActor
@Suite("Book rows → leaves, and same-day sorts — integration via real FFI")
struct BookRowLeafIntegrationTests {

    private func tempApi() throws -> (PinkhaApi, URL) {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_rowleaf_\(UUID().uuidString).db")
        return (try PinkhaApi(dbPath: url.path), url)
    }

    private func cleanup(_ url: URL) {
        for suffix in ["", "-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: url.path + suffix)
        }
    }

    @Test func rowsBoundWithoutThePageLinkCellStillNameTheirLeaf() throws {
        let (api, url) = try tempApi(); defer { cleanup(url) }
        let bookId = try api.createBook(title: "Mine")
        // Made in the app before the book screen ever opened it: no
        // page-link column yet.
        let made = try api.createLeafInBook(bookId: bookId, title: "Made", valuesJson: "{}")
        let filed = try api.createLeaf(title: "Filed")
        _ = try api.attachLeafToBook(bookId: bookId, leafId: filed, valuesJson: "{}")

        let vm = BookViewModel(bookId: bookId, api: api)
        vm.load()  // adds the page-link column, empty for these rows
        let leaves = Set(vm.entries.compactMap { vm.leafId(for: $0) })
        #expect(leaves == [made, filed], "every row opens a leaf")
        #expect(Set(vm.pageOrder.stops.map(\.leafId)) == [made, filed])
    }

    @Test func aBlankLeafIdIsNoLeaf() throws {
        let entry = EntryFfi(id: "e", createdAt: "", values: [:], leafId: "")
        let vm = BookViewModel(bookId: "b", api: try PinkhaApi(dbPath: ":memory:"))
        #expect(vm.leafId(for: entry) == nil)
    }

    @Test func sameDayPublicationsFollowTheirCreationInTheBookAndThePageTurn() throws {
        let (api, url) = try tempApi(); defer { cleanup(url) }
        let bookId = try api.createBook(title: "Journal")
        var ids: [String: String] = [:]
        for title in ["Dawn", "Noon", "Dusk"] {
            ids[title] = try api.createLeaf(title: title)
            Thread.sleep(forTimeInterval: 0.01)
        }
        for title in ["Dusk", "Dawn", "Noon"] {
            let entry = try api.attachLeafToBook(bookId: bookId, leafId: try #require(ids[title]), valuesJson: "{}")
            try api.updateEntryPublishedAt(bookId: bookId, entryId: entry, newPublishedAt: "2026-12-15")
        }
        let vm = BookViewModel(bookId: bookId, api: api)
        vm.load()
        let names = Dictionary(uniqueKeysWithValues: ids.map { ($1, $0) })
        func shown() -> [String] { vm.entries.compactMap { vm.leafId(for: $0) }.compactMap { names[$0] } }

        vm.setDateSort(.published, ascending: true)
        #expect(shown() == ["Dawn", "Noon", "Dusk"])
        vm.setDateSort(.published, ascending: false)
        #expect(shown() == ["Dusk", "Noon", "Dawn"])

        let fromHome = OpeningMemo().opening(leafId: try #require(ids["Noon"]), bookOrder: nil, api: api)
        guard case .paged(let order) = fromHome else {
            Issue.record("Noon should page"); return
        }
        // The book was left sorted newest first: the page turn follows it.
        #expect(order.stops.compactMap { names[$0.leafId] } == ["Dusk", "Noon", "Dawn"])
    }
}
