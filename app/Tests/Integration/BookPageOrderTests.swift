import Testing
import Foundation
import PinkhaFFI
@testable import BookFeature
@testable import LeafFeature
@testable import Pinkha

/// The order a leaf opened from a book pages through, built on a real book:
/// rows created through the FFI, sorted by Rust's `query_book`.
@MainActor
@Suite("Book page order — integration via real FFI")
struct BookPageOrderTests {

    private func makeVM() throws -> (BookViewModel, URL) {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_pageorder_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: url.path)
        let bookId = try api.createBook(title: "Journal")
        let vm = BookViewModel(bookId: bookId, api: api)
        vm.load()
        return (vm, url)
    }

    private func cleanup(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
        try? FileManager.default.removeItem(at: url.appendingPathExtension("wal"))
        try? FileManager.default.removeItem(at: url.appendingPathExtension("shm"))
    }

    /// Adds one row per title, each backed by its own leaf.
    private func addRows(_ titles: [String], to vm: BookViewModel) throws {
        let nameId = try #require(vm.namePropertyId)
        for title in titles {
            vm.addEntry()
            let entry = try #require(vm.entries.last)
            vm.updateCell(
                entryId: entry.id, propertyId: nameId,
                value: .title([InlineTextFfi(content: title, styles: [])]))
        }
    }

    @Test func followsTheRowsWithTheirTitles() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        try addRows(["Monday", "Tuesday", "Wednesday"], to: vm)

        let order = vm.pageOrder
        #expect(order.stops.map(\.title) == ["Monday", "Tuesday", "Wednesday"])
        #expect(order.stops.map(\.leafId) == vm.entries.compactMap { vm.leafId(for: $0) })
        let tuesday = order.stops[1].leafId
        #expect(order.neighbour(of: tuesday, forward: true)?.title == "Wednesday")
        #expect(order.neighbour(of: tuesday, forward: false)?.title == "Monday")
    }

    @Test func followsTheActiveViewSort() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        try addRows(["Banana", "Cherry", "Apple"], to: vm)
        // Sorted on a Number column: Rust's `compare_values` does not order
        // Title values (they compare equal), so a sort on the name column
        // would leave the rows as they are.
        vm.addProperty(name: "Rank", type: .number)
        let rankId = try #require(vm.properties.first { $0.name == "Rank" }?.id)
        for (entry, rank) in zip(vm.entries, [2.0, 3.0, 1.0]) {
            vm.updateCell(entryId: entry.id, propertyId: rankId, value: .number(rank))
        }

        vm.cycleSort(propertyId: rankId)  // ascending
        #expect(vm.pageOrder.stops.map(\.title) == ["Apple", "Banana", "Cherry"])

        vm.cycleSort(propertyId: rankId)  // descending
        #expect(vm.pageOrder.stops.map(\.title) == ["Cherry", "Banana", "Apple"])
    }

    @Test func followsTheSearchFilter() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        try addRows(["Draft one", "Final", "Draft two"], to: vm)

        vm.searchQuery = "draft"
        let titles = vm.pageOrder.stops.map(\.title)
        #expect(titles == ["Draft one", "Draft two"])

        // Every stop opens a leaf that really exists.
        for stop in vm.pageOrder.stops {
            #expect(throws: Never.self) { _ = try vm.api.getLeafJson(id: stop.leafId) }
        }
    }
}
