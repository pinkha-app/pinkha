import Testing
import Foundation
import PinkhaFFI
@testable import BookFeature
@testable import LeafFeature

/// Linking books from their settings, and opening a leaf that can turn into
/// the linked book (#545), through the real FFI.
@MainActor
@Suite("Next and previous book — settings and opening, via real FFI")
struct BookChainIntegrationTests {

    private final class Library {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_chain_\(UUID().uuidString).db")
        let api: PinkhaApi

        init() throws { api = try PinkhaApi(dbPath: url.path) }

        deinit {
            for suffix in ["", "-wal", "-shm"] {
                try? FileManager.default.removeItem(atPath: url.path + suffix)
            }
        }
    }

    /// A book screen on a new book of two leaves, « <title> 1 » and « <title> 2 ».
    private func openBook(_ title: String, in library: Library) throws -> BookViewModel {
        let id = try library.api.createBook(title: title)
        let vm = BookViewModel(bookId: id, api: library.api)
        vm.load()
        for n in 1...2 {
            _ = try library.api.createLeafInBook(bookId: id, title: "\(title) \(n)", valuesJson: "{}")
        }
        vm.load()
        vm.loadBookLinks()
        return vm
    }

    private func leaf(_ title: String, of vm: BookViewModel) throws -> String {
        try #require(vm.pageOrder.stops.first { $0.title == title }?.leafId)
    }

    @Test func aLinkSetInOneBookShowsInTheOther() throws {
        let library = try Library()
        let (a, b) = (try openBook("A", in: library), try openBook("B", in: library))
        a.loadBookLinks()
        #expect(a.linkableBooks.map(\.titlePlain) == ["B"], "never itself")

        b.chooseLinkedBook(a.bookId, at: .previous)
        a.loadBookLinks()
        #expect(a.linkedBookId(at: .next) == b.bookId)
        #expect(b.linkedBookId(at: .previous) == a.bookId)

        a.chooseLinkedBook(nil, at: .next)
        b.loadBookLinks()
        #expect(b.linkedBookId(at: .previous) == nil)
    }

    @Test func aReplacementWaitsForTheAnswer() throws {
        let library = try Library()
        let (a, b, c) = (try openBook("A", in: library), try openBook("B", in: library),
                         try openBook("C", in: library))
        a.chooseLinkedBook(b.bookId, at: .next)
        #expect(a.linkReplacement == nil, "nothing to replace")

        c.chooseLinkedBook(b.bookId, at: .next)
        let asked = try #require(c.linkReplacement)
        #expect(asked.replaced.map(\.first.titlePlain) == ["A"])
        #expect(asked.replaced.map(\.second.titlePlain) == ["B"])
        a.loadBookLinks()
        #expect(a.linkedBookId(at: .next) == b.bookId, "not before the answer")

        c.confirm(asked)
        a.loadBookLinks()
        #expect(a.linkedBookId(at: .next) == nil)
        #expect(c.linkedBookId(at: .next) == b.bookId)
    }

    @Test func aLoopIsReportedAndChangesNothing() throws {
        let library = try Library()
        let (a, b) = (try openBook("A", in: library), try openBook("B", in: library))
        a.chooseLinkedBook(b.bookId, at: .next)
        b.loadBookLinks()
        b.chooseLinkedBook(a.bookId, at: .next)
        #expect(b.linkLoop == BookLinkLoop(leading: "A", reached: "B"))
        #expect(b.linkedBookId(at: .next) == nil)
        #expect(b.errorMessage == nil, "said once, by its own alert")
    }

    @Test func fromTheHomeAndFromTheBookTheLastLeafLeadsToTheNextBook() throws {
        let library = try Library()
        let (a, b) = (try openBook("A", in: library), try openBook("B", in: library))
        a.chooseLinkedBook(b.bookId, at: .next)
        let last = try leaf("A 2", of: a)
        for shown in [nil, a.pageOrder] {
            let opening = OpeningMemo().opening(leafId: last, bookOrder: shown, api: library.api)
            guard case .paged(let order) = opening else {
                Issue.record("not paged")
                return
            }
            let start = LeafPagePosition(leafId: last)
            let next = try #require(start.neighbour(forward: true, openedIn: order))
            #expect(next.title == "B 1")
            #expect(next.enteredBook == .init(id: b.bookId, title: "B"))

            let arrived = start.turned(to: next, openedIn: order) {
                LeafPageOrder.entered(leafId: $0, bookId: $1, api: library.api)
            }
            #expect(arrived.neighbour(forward: true, openedIn: order)?.title == "B 2")
            #expect(arrived.neighbour(forward: false, openedIn: order)?.leafId == last)
        }
    }

    @Test func aLiveBookViewKeepsItsWayOut() throws {
        let library = try Library()
        let (a, b) = (try openBook("A", in: library), try openBook("B", in: library))
        a.chooseLinkedBook(b.bookId, at: .next)
        let last = try leaf("A 2", of: a)
        let memo = OpeningMemo()
        _ = memo.opening(leafId: last, bookOrder: a.pageOrder, api: library.api)
        // The view re-renders behind the leaf, with an order of its own.
        guard case .paged(let order) = memo.opening(leafId: last, bookOrder: a.pageOrder, api: library.api)
        else {
            Issue.record("not paged")
            return
        }
        #expect(order.neighbour(of: last, forward: true)?.title == "B 1")
    }
}
