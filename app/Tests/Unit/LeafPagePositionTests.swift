import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature

// Turning past the end of a book into the linked one (#545): where the
// reader lands, and what they can turn to from there.

/// « Volume One » (a1, a2) → « Volume Two » (b1, b2), as Rust gives them.
private enum Volumes {
    static let one = LeafPageStop.LinkedBook(id: "one", title: "Volume One")
    static let two = LeafPageStop.LinkedBook(id: "two", title: "Volume Two")

    static let first = LeafPageOrder(
        bookId: "one",
        stops: [LeafPageStop(leafId: "a1", title: "A1"), LeafPageStop(leafId: "a2", title: "A2")],
        ends: LeafPageEnds(next: LeafPageStop(leafId: "b1", title: "B1", enteredBook: two)))

    static let second = LeafPageOrder(
        bookId: "two",
        stops: [LeafPageStop(leafId: "b1", title: "B1"), LeafPageStop(leafId: "b2", title: "B2")],
        ends: LeafPageEnds(previous: LeafPageStop(leafId: "a2", title: "A2", enteredBook: one)))

    static func read(_ leafId: String, _ bookId: String) -> LeafPageOrder? {
        bookId == "two" ? second : first
    }
}

private extension LeafPagePosition {
    func turned(forward: Bool, openedIn opened: LeafPageOrder = Volumes.first) -> LeafPagePosition {
        guard let stop = neighbour(forward: forward, openedIn: opened) else { return self }
        return turned(to: stop, openedIn: opened, readBook: Volumes.read)
    }
}

@Suite("Page position — across linked books")
struct LeafPagePositionTests {

    @Test func insideABookTheNextLeafNamesNoBook() {
        let next = LeafPagePosition(leafId: "a1").neighbour(forward: true, openedIn: Volumes.first)
        #expect(next == LeafPageStop(leafId: "a2", title: "A2"))
        #expect(next?.enteredBook == nil)
    }

    @Test func pastTheLastLeafTheNextBookIsNamed() {
        let next = LeafPagePosition(leafId: "a2").neighbour(forward: true, openedIn: Volumes.first)
        #expect(next?.leafId == "b1")
        #expect(next?.enteredBook == Volumes.two)
    }

    @Test func theReaderGoesOnInTheNextBookAndComesBack() {
        var position = LeafPagePosition(leafId: "a2").turned(forward: true)
        #expect(position.leafId == "b1")
        position = position.turned(forward: true)
        #expect(position.leafId == "b2")
        #expect(position.neighbour(forward: true, openedIn: Volumes.first) == nil, "the chain ends")

        position = position.turned(forward: false).turned(forward: false)
        #expect(position == LeafPagePosition(leafId: "a2"), "back in the order it was opened in")
    }

    @Test func comingBackToALeafTheOpeningViewHidesReadsTheBook() {
        // Opened from a search in the book that showed only A1.
        let searched = LeafPageOrder(
            bookId: "one", stops: [LeafPageStop(leafId: "a1", title: "A1")], ends: Volumes.first.ends)
        let back = LeafPagePosition(leafId: "a1")
            .turned(forward: true, openedIn: searched)
            .turned(forward: false, openedIn: searched)
        #expect(back.leafId == "a2")
        #expect(back.neighbour(forward: false, openedIn: searched)?.leafId == "a1")
    }

    @Test func aLeafBoundToBothBooksIsPlacedInTheOneEntered() {
        let shared = LeafPageStop(leafId: "s", title: "S")
        let one = LeafPageOrder(
            bookId: "one", stops: [shared],
            ends: LeafPageEnds(next: LeafPageStop(leafId: "s", title: "S", enteredBook: Volumes.two)))
        let two = LeafPageOrder(bookId: "two", stops: [shared, LeafPageStop(leafId: "b", title: "B")])
        let start = LeafPagePosition(leafId: "s")
        let entered = start.turned(
            to: start.neighbour(forward: true, openedIn: one)!, openedIn: one, readBook: { _, _ in two })
        #expect(entered.leafId == "s")
        #expect(entered.neighbour(forward: true, openedIn: one)?.leafId == "b")
    }

    @Test func aBookThatCannotBeReadLeavesTheReaderOnItsLeaf() {
        let start = LeafPagePosition(leafId: "a2")
        let stuck = start.turned(
            to: start.neighbour(forward: true, openedIn: Volumes.first)!,
            openedIn: Volumes.first, readBook: { _, _ in nil })
        #expect(stuck.leafId == "b1")
        #expect(!stuck.canPage(openedIn: Volumes.first))
    }

    @Test func theOnlyLeafOfALinkedBookPages() {
        let single = LeafPageOrder(
            bookId: "one", stops: [LeafPageStop(leafId: "a", title: "A")], ends: Volumes.first.ends)
        #expect(LeafOpening.decide(leafId: "a", bookOrder: nil) { single } == .paged(single))
    }
}

/// The curl does not start under XCUITest (#519), so what it turns to at the
/// end of a book is checked here, on the session itself.
@MainActor
@Suite("Curl — the page it offers across linked books")
struct PageCurlCrossingTests {

    private final class Pan: UIPanGestureRecognizer {
        var dx: CGFloat = 0
        override func translation(in view: UIView?) -> CGPoint { CGPoint(x: dx, y: 0) }
        override func velocity(in view: UIView?) -> CGPoint { CGPoint(x: dx, y: 0) }
        /// From the edge the page is pulled by.
        override func location(in view: UIView?) -> CGPoint { CGPoint(x: (dx < 0 ? 320 : 0) + dx, y: 240) }
    }

    @MainActor
    private final class Reader {
        var position: LeafPagePosition
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
        let host = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
        private(set) var session: PageCurlSession!

        init(on leafId: String) {
            position = LeafPagePosition(leafId: leafId)
            window.addSubview(host)
            window.isHidden = false
            var actions = PageEdgeActions()
            actions.isEnabled = { [unowned self] in position.canPage(openedIn: Volumes.first) }
            actions.hasNeighbour = { [unowned self] in
                position.neighbour(forward: $0, openedIn: Volumes.first) != nil
            }
            actions.curlBegan = { [unowned self] in position = position.turned(forward: $0) }
            session = PageCurlSession(host: host, actions: actions)
        }

        func startsCurling(forward: Bool) -> Bool {
            let pan = Pan()
            pan.dx = forward ? -40 : 40
            return session.shouldBegin(pan) { true }
        }

        /// Whether the page view controller is given a page on that side.
        func offersPage(forward: Bool) -> Bool {
            let pages = window.subviews.compactMap { $0.next as? UIPageViewController }.first
            guard let pages, let current = pages.viewControllers?.first else { return false }
            let page = forward
                ? session.pageViewController(pages, viewControllerAfter: current)
                : session.pageViewController(pages, viewControllerBefore: current)
            return page != nil
        }
    }

    @Test func theLastLeafCurlsIntoTheNextBook() {
        let reader = Reader(on: "a2")
        #expect(reader.startsCurling(forward: true))
        #expect(reader.offersPage(forward: true))
        #expect(!reader.offersPage(forward: false), "only the side being pulled")
        #expect(reader.position.leafId == "b1")
    }

    @Test func theFirstLeafCurlsBackIntoThePreviousBook() {
        let reader = Reader(on: "a2")
        reader.position = reader.position.turned(forward: true)
        #expect(reader.startsCurling(forward: false))
        #expect(reader.offersPage(forward: false))
        #expect(reader.position.leafId == "a2")
    }

    @Test func theEndOfTheChainDoesNotCurl() {
        let reader = Reader(on: "a1")
        #expect(!reader.startsCurling(forward: false))
        #expect(!reader.offersPage(forward: false))
        #expect(reader.position.leafId == "a1")
    }
}
