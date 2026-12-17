import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import BookFeature
@testable import LeafFeature
@testable import Pinkha

/// A leaf of a book opened from outside it (issues #514, #522): the ids the
/// Library home and Search hand to `OpenedLeaf` must give a pager in the
/// order the book shows right now — the view it was left on, with its sort —
/// exactly as the book view itself pages.
@MainActor
@Suite("Leaf opening — from the home, Search and a book view, via real FFI")
struct LeafOpeningIntegrationTests {

    /// « Banana, Cherry, Apple » in a book whose default List view is left
    /// unsorted, and whose Table view — active, as the reader left it, and
    /// remembered as such — is sorted by rank: Apple, Banana, Cherry.
    private func makeBook() throws -> (BookViewModel, URL) {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_opening_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: url.path)
        let bookId = try api.createBook(title: "Fruit")
        let vm = BookViewModel(bookId: bookId, api: api)
        vm.load()  // the Title and page-link columns, as the book screen makes them
        vm.addProperty(name: "Rank", type: .number)
        let rankId = try #require(vm.properties.first { $0.name == "Rank" }?.id)
        // The way « New leaf in book » files a leaf: a real leaf, titled,
        // bound by `leaf_id` and by the page-link cell.
        for (title, rank) in [("Banana", 2.0), ("Cherry", 3.0), ("Apple", 1.0)] {
            _ = try api.createLeafInBook(
                bookId: bookId, title: title, valuesJson: "{\"\(rankId)\":{\"Number\":\(rank)}}")
        }
        vm.load()
        vm.addView(type: .table)
        vm.cycleSort(propertyId: rankId)  // ascending, on the Table only
        return (vm, url)
    }

    private func cleanup(_ url: URL) {
        for suffix in ["", "-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: url.path + suffix)
        }
    }

    private func titles(_ opening: LeafOpening) -> [String] {
        guard case .paged(let order) = opening else { return [] }
        return order.stops.map(\.title)
    }

    @Test func fromTheHomeABoundLeafPagesInTheBooksCurrentOrder() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let store = PinkhaStore(api: vm.api)
        store.load()
        let banana = try #require(store.leaves.first { $0.titlePlain == "Banana" })

        let opening = OpeningMemo().opening(leafId: banana.id, bookOrder: nil, api: vm.api)
        #expect(titles(opening) == ["Apple", "Banana", "Cherry"])
        #expect(opening == .paged(vm.pageOrder), "the same pages as from the book view")
        guard case .paged(let order) = opening else { return }
        // Right edge → next, the row below; left edge → previous.
        #expect(order.neighbour(of: banana.id, forward: true)?.title == "Cherry")
        #expect(order.neighbour(of: banana.id, forward: false)?.title == "Apple")
    }

    @Test func fromSearchABoundLeafPagesInTheBooksCurrentOrder() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let hit = try #require(try vm.api.superSearch(query: "Apple").leavesByTitle.first)

        let opening = OpeningMemo().opening(leafId: hit.id, bookOrder: nil, api: vm.api)
        #expect(titles(opening) == ["Apple", "Banana", "Cherry"])
    }

    @Test func theNextOpeningFollowsTheBooksNewSortAndView() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let rankId = try #require(vm.properties.first { $0.name == "Rank" }?.id)
        let cherry = try #require(vm.pageOrder.stops.first { $0.title == "Cherry" })
        func fromHome() -> [String] {
            titles(OpeningMemo().opening(leafId: cherry.leafId, bookOrder: nil, api: vm.api))
        }

        vm.cycleSort(propertyId: rankId)  // the Table, now descending
        #expect(fromHome() == ["Cherry", "Banana", "Apple"])

        let list = try #require(vm.views.first { if case .list = $0.type { return true }; return false })
        vm.activateView(id: list.id)  // back to the unsorted List
        #expect(fromHome() == ["Banana", "Cherry", "Apple"])
        #expect(vm.pageOrder.stops.map(\.title) == ["Banana", "Cherry", "Apple"],
                "the book view shows the List's own rows after the switch")

        // Reopening the book lands on the view it was left on.
        let reopened = BookViewModel(bookId: vm.bookId, api: vm.api)
        reopened.load()
        #expect(reopened.activeViewId == list.id)
    }

    @Test func fromTheBookViewTheLeafPagesInThatViewOrder() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let banana = try #require(vm.pageOrder.stops.first { $0.title == "Banana" })

        let opening = OpeningMemo().opening(leafId: banana.leafId, bookOrder: vm.pageOrder, api: vm.api)
        #expect(titles(opening) == ["Apple", "Banana", "Cherry"])
    }

    @Test func aLooseLeafOpensAloneFromTheHome() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let loose = try vm.api.createLeaf(title: "Loose")
        #expect(OpeningMemo().opening(leafId: loose, bookOrder: nil, api: vm.api) == .alone)
    }

    @Test func theMemoFollowsALiveBookViewButNeverRemountsALooseLeaf() throws {
        let (vm, url) = try makeBook(); defer { cleanup(url) }
        let order = vm.pageOrder
        let banana = try #require(order.stops.first { $0.title == "Banana" })
        let memo = OpeningMemo()
        #expect(memo.opening(leafId: banana.leafId, bookOrder: order, api: vm.api) == .paged(order))
        let reversed = LeafPageOrder(stops: order.stops.reversed())
        #expect(memo.opening(leafId: banana.leafId, bookOrder: reversed, api: vm.api) == .paged(reversed))

        let loose = try vm.api.createLeaf(title: "Loose")
        let looseMemo = OpeningMemo()
        #expect(looseMemo.opening(leafId: loose, bookOrder: nil, api: vm.api) == .alone)
        // Decided once: switching to a pager would remount the editor.
        #expect(looseMemo.opening(leafId: loose, bookOrder: order, api: vm.api) == .alone)
    }
}
