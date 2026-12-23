import Testing
import PinkhaFFI
@testable import LeafFeature

// The one decision every entry point makes when it opens a leaf (issue #514):
// page through a book, or open alone.

@Suite("Leaf opening — paged or alone")
struct LeafOpeningTests {
    private let book = LeafPageOrder(stops: [
        LeafPageStop(leafId: "a", title: "One"),
        LeafPageStop(leafId: "b", title: "Two"),
        LeafPageStop(leafId: "c", title: "Three"),
    ])
    private let otherView = LeafPageOrder(stops: [
        LeafPageStop(leafId: "c", title: "Three"),
        LeafPageStop(leafId: "b", title: "Two"),
    ])

    @Test func aBookViewKeepsItsOwnOrderAndNeverAsksRust() {
        var asked = false
        let opening = LeafOpening.decide(leafId: "b", bookOrder: otherView) {
            asked = true
            return book
        }
        #expect(opening == .paged(otherView))
        #expect(!asked)
    }

    @Test func fromAnywhereElseTheBoundBookDecides() {
        let opening = LeafOpening.decide(leafId: "b", bookOrder: nil) { book }
        #expect(opening == .paged(book))
    }

    @Test func aLooseLeafOpensAlone() {
        #expect(LeafOpening.decide(leafId: "z", bookOrder: nil) { nil } == .alone)
    }

    @Test func theOnlyLeafOfItsBookOpensAlone() {
        let single = LeafPageOrder(stops: [LeafPageStop(leafId: "a", title: "One")])
        #expect(LeafOpening.decide(leafId: "a", bookOrder: nil) { single } == .alone)
    }

    @Test func aBookViewThatDoesNotShowTheLeafFallsBackToItsBook() {
        // Opened from a book view, but the leaf is not among its rows (a
        // sub-page link inside a paged leaf, say).
        let opening = LeafOpening.decide(leafId: "a", bookOrder: otherView) { book }
        #expect(opening == .paged(book))
    }

    @Test func theRustContextBecomesAnOrder() {
        let context = LeafBookContextFfi(
            bookId: "book",
            stops: [
                LeafPageStopFfi(leafId: "a", title: "One"),
                LeafPageStopFfi(leafId: "b", title: "Two"),
            ],
            index: 1,
            crossings: BookCrossingsFfi(previous: nil, next: nil))
        let order = LeafPageOrder(context: context)
        #expect(order.stops.map(\.title) == ["One", "Two"])
        #expect(order.neighbour(of: "b", forward: false)?.leafId == "a")
    }
}
