import Testing
import UIKit
import CoreGraphics
import PinkhaFFI
@testable import LeafFeature
@testable import BookFeature

// The page turn between the leaves of a book: which leaf comes next, and the
// arithmetic of the slide ported from ONT's chapter swipe. The values are the
// ones ONT tuned on a device; these tests pin them so a "harmless" tweak
// shows up as a red test rather than as a different feel under the finger.

@Suite("Page order — neighbours in a book")
struct LeafPageOrderTests {
    private let order = LeafPageOrder(stops: [
        LeafPageStop(leafId: "a", title: "First"),
        LeafPageStop(leafId: "b", title: "Second"),
        LeafPageStop(leafId: "c", title: "Third"),
    ])

    @Test func nextAndPreviousInTheMiddle() {
        #expect(order.neighbour(of: "b", forward: true)?.leafId == "c")
        #expect(order.neighbour(of: "b", forward: false)?.leafId == "a")
    }

    @Test func nothingBeforeTheFirstLeaf() {
        #expect(order.neighbour(of: "a", forward: false) == nil)
        #expect(order.neighbour(of: "a", forward: true)?.title == "Second")
    }

    @Test func nothingAfterTheLastLeaf() {
        #expect(order.neighbour(of: "c", forward: true) == nil)
        #expect(order.neighbour(of: "c", forward: false)?.leafId == "b")
    }

    @Test func aLeafOutsideTheOrderHasNoNeighbours() {
        #expect(order.neighbour(of: "z", forward: true) == nil)
        #expect(order.neighbour(of: "z", forward: false) == nil)
        #expect(order.canPage(from: "z") == false)
    }

    @Test func aSingleLeafDoesNotPage() {
        let alone = LeafPageOrder(stops: [LeafPageStop(leafId: "a", title: "")])
        #expect(alone.canPage(from: "a") == false)
        #expect(order.canPage(from: "a"))
    }

    @Test func aLeafBoundTwiceKeepsItsFirstPlace() {
        let twice = LeafPageOrder(stops: [
            LeafPageStop(leafId: "a", title: ""),
            LeafPageStop(leafId: "b", title: ""),
            LeafPageStop(leafId: "a", title: ""),
        ])
        #expect(twice.stops.map(\.leafId) == ["a", "b"])
        #expect(twice.neighbour(of: "b", forward: true) == nil)
    }
}

@Suite("Slide — ONT's thresholds")
struct PageSlideGeometryTests {
    @Test func thresholdClearsTheFoldOnAPhone() {
        // 393 pt wide, 20 pt margin: the fold rule (96 − 20 + 14 = 90) beats
        // the 12 % floor (47).
        #expect(PageSlideGeometry.threshold(width: 393, pageMargin: 20) == 90)
    }

    @Test func thresholdFallsBackToTwelvePercentOnWideScreens() {
        #expect(PageSlideGeometry.threshold(width: 1000, pageMargin: 20) == 120)
    }

    @Test func aWiderMarginLowersTheThreshold() {
        // The margin carries no glyph, so it absorbs part of the bite.
        #expect(PageSlideGeometry.threshold(width: 393, pageMargin: 60) == 50)
    }

    @Test func overshootIsResistedToAThirdAndCapped() {
        #expect(PageSlideGeometry.overshoot(distance: 80, threshold: 90) == 0)
        #expect(PageSlideGeometry.overshoot(distance: 120, threshold: 90) == 10)
        #expect(PageSlideGeometry.overshoot(distance: 500, threshold: 90) == 26)
    }

    @Test func pageAndFoldGainTheSameOvershoot() {
        let threshold: CGFloat = 90
        let slide = PageSlideGeometry.slide(distance: 150, threshold: threshold, direction: -1)
        let bite = PageSlideGeometry.bite(distance: 150, threshold: threshold)
        #expect(abs(slide - -110) < 1e-9)
        #expect(abs(bite - 116) < 1e-9)
        // The margin that keeps the fold off the letters is the same at the
        // threshold and beyond it.
        #expect(abs((bite - abs(slide)) - (PageSlideGeometry.maxBite - threshold)) < 1e-9)
    }

    @Test func endOfBookResistsAtAQuarter() {
        #expect(PageSlideGeometry.endResistance(dx: -40, threshold: 90) == -10)
        #expect(PageSlideGeometry.endResistance(dx: 1000, threshold: 90) == 90)
    }

    @Test func armingHasAFivePointSlack() {
        #expect(PageSlideGeometry.isArmed(distance: 89, threshold: 90, wasArmed: false) == false)
        #expect(PageSlideGeometry.isArmed(distance: 90, threshold: 90, wasArmed: false))
        #expect(PageSlideGeometry.isArmed(distance: 86, threshold: 90, wasArmed: true))
        #expect(PageSlideGeometry.isArmed(distance: 84, threshold: 90, wasArmed: true) == false)
    }

    @Test func densityGrowsThenJumpsWhenArmed() {
        #expect(PageSlideGeometry.density(armed: false, progress: 0) == 0.28)
        #expect(abs(PageSlideGeometry.density(armed: false, progress: 1) - 0.72) < 1e-9)
        #expect(PageSlideGeometry.density(armed: true, progress: 0.5) == 1)
    }

    @Test func releaseTurnsAtTheThresholdOrOnAFlick() {
        #expect(PageSlideGeometry.turns(dx: -90, predictedDx: -90, threshold: 90, width: 393))
        #expect(PageSlideGeometry.turns(dx: -60, predictedDx: -60, threshold: 90, width: 393) == false)
        #expect(PageSlideGeometry.turns(dx: -60, predictedDx: -200, threshold: 90, width: 393))
    }

    @Test func horizontalMeansHalfAgainTheVertical() {
        #expect(PageEdge.isHorizontal(dx: 31, dy: 20))
        #expect(PageEdge.isHorizontal(dx: 30, dy: 20) == false)
        #expect(PageEdge.isHorizontal(dx: -40, dy: 5))
    }

    @Test func goingBackTakesAQuarterOfThePageOrAFlick() {
        #expect(BackSwipeEdge.goesBack(dx: 101, predictedDx: 101, width: 400))
        #expect(!BackSwipeEdge.goesBack(dx: 60, predictedDx: 90, width: 400))
        #expect(BackSwipeEdge.goesBack(dx: 60, predictedDx: 700, width: 400))
        #expect(!BackSwipeEdge.goesBack(dx: -10, predictedDx: 700, width: 400), "the finger came back")
    }

    @MainActor
    @Test func whereASwipeStartsDecidesWhatItTurns() {
        let page = UIView(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
        func turns(_ forward: Bool, from x: CGFloat, locked: Bool = false, previous: Bool = true) -> Bool {
            var actions = PageEdgeActions()
            actions.isReadOnly = { locked }
            actions.hasNeighbour = { $0 || previous }
            return PageEdge.turns(forward: forward, from: x, in: page, actions: actions)
        }
        #expect(turns(false, from: 40))
        #expect(!turns(false, from: 40, previous: false), "the first page leaves its edge to the way back")
        #expect(!turns(false, from: 60, locked: true), "further in, a right swipe goes back")
        #expect(turns(true, from: 390))
        #expect(!turns(true, from: 200), "the rows of an open leaf keep their own swipes")
        #expect(turns(true, from: 200, locked: true))
    }

    @Test func flickProjectionMatchesNormalDeceleration() {
        // 1 000 pt/s at the normal rate (0.998) still travels ~499 pt.
        #expect(abs(EdgeSlideRecognizer.projection(of: 1000) - 499) < 1)
    }
}

@Suite("Book — the order a leaf pages through")
struct BookDisplayOrderTests {
    private func entry(_ id: String) -> EntryFfi {
        EntryFfi(id: id, createdAt: "", values: [:], leafId: nil)
    }

    @Test func tableShowsEveryEntry() {
        let all = [entry("1"), entry("2"), entry("3")]
        let rows = BookViewModel.displayOrder(
            viewType: .table, entries: all, filtered: [entry("2")], grouped: [], dateTree: nil)
        #expect(rows.map(\.id) == ["1", "2", "3"])
    }

    @Test func listWalksItsGroupsInOrder() {
        let rows = BookViewModel.displayOrder(
            viewType: .list, entries: [], filtered: [],
            grouped: [[entry("b1"), entry("b2")], [entry("a1")]], dateTree: nil)
        #expect(rows.map(\.id) == ["b1", "b2", "a1"])
    }

    @Test func dateGroupedListReadsMonthsBeforeLooseEntries() {
        let tree = [
            DateGroupNodeFfi(labelYear: 2026, labelMonth: nil, labelDay: nil, entries: [], children: [
                DateGroupNodeFfi(labelYear: 2026, labelMonth: 12, labelDay: nil, entries: [entry("dec")], children: []),
                DateGroupNodeFfi(labelYear: 2026, labelMonth: 11, labelDay: nil, entries: [entry("nov")], children: []),
            ]),
            DateGroupNodeFfi(labelYear: nil, labelMonth: nil, labelDay: nil, entries: [entry("undated")], children: []),
        ]
        let rows = BookViewModel.displayOrder(
            viewType: .list, entries: [], filtered: [], grouped: [[entry("ignored")]], dateTree: tree)
        #expect(rows.map(\.id) == ["dec", "nov", "undated"])
    }

    @Test func galleryAndCalendarShowTheFilteredEntries() {
        let filtered = [entry("2"), entry("1")]
        for type in [ViewTypeFfi.gallery, .calendar(propertyId: "p")] {
            let rows = BookViewModel.displayOrder(
                viewType: type, entries: [entry("1"), entry("2"), entry("3")],
                filtered: filtered, grouped: [], dateTree: nil)
            #expect(rows.map(\.id) == ["2", "1"])
        }
    }

    @Test func boardWalksItsColumns() {
        let rows = BookViewModel.displayOrder(
            viewType: .kanban(groupBy: "status"), entries: [], filtered: [],
            grouped: [[entry("todo")], [entry("done1"), entry("done2")]], dateTree: nil)
        #expect(rows.map(\.id) == ["todo", "done1", "done2"])
    }
}
