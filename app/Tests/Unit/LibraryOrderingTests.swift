import Foundation
import Testing
import PinkhaCore
import PinkhaFFI
@testable import LibraryFeature

/// The order and sections shared by the Library's « All » list and a
/// shelf's leaves (#650). Name and dates are ordered by Rust and covered
/// there; what Swift still decides is the « last opened » order and the
/// grouping.
@Suite("Library ordering — shared by the Library and a shelf")
@MainActor
struct LibraryOrderingTests {

    private func leaf(_ id: String, _ title: String, updated: String = "2020-01-01T00:00:00Z") -> WorkspaceItem {
        .leaf(LeafMetaFfi(id: id, titlePlain: title, titleJson: "[]", cover: nil,
                          updatedAt: updated, createdAt: updated, publishedAt: updated,
                          shelfId: "shelf", parentLeafId: nil, icon: nil,
                          pinnedAt: nil, manualOrder: nil))
    }

    @Test func lastOpenedPutsTheMostRecentFirstAndTheNeverOpenedLast() {
        let items = [leaf("a", "A"), leaf("b", "B"), leaf("c", "C")]
        let sorted = LibraryOrdering.sorted(items, by: .lastOpened, ascending: false,
                                            api: nil, recentlyViewed: ["c", "a"])
        #expect(sorted.map(\.id) == ["c", "a", "b"])
    }

    @Test func lastOpenedAscendingReadsTheOtherWay() {
        let items = [leaf("a", "A"), leaf("b", "B"), leaf("c", "C")]
        let sorted = LibraryOrdering.sorted(items, by: .lastOpened, ascending: true,
                                            api: nil, recentlyViewed: ["c", "a"])
        #expect(sorted.map(\.id) == ["b", "a", "c"])
    }

    @Test func anArrangementIsReadBackAsItWasStored() {
        #expect(Arrangement.ids("") == [])
        #expect(Arrangement.ids(Arrangement.stored(["b", "a"])) == ["b", "a"])
    }

    @Test func withoutALibraryAMoveChangesNothing() {
        let stored = Arrangement.moving([leaf("a", "A"), leaf("b", "B")], from: [1], to: 0,
                                        in: "a,b", api: nil)
        #expect(stored == "a,b")
    }

    @Test func noGroupingGivesOneHeaderlessSection() {
        let groups = LibraryOrdering.grouped([leaf("a", "A")], by: .none, ascending: false,
                                             recentlyViewed: [])
        #expect(groups.count == 1)
        #expect(groups.first?.title == nil)
    }

    @Test func groupingByNameFollowsTheFirstLetterAndTheOrder() {
        let items = [leaf("a", "apple"), leaf("b", "Banana"), leaf("c", "42 notes")]
        let groups = LibraryOrdering.grouped(items, by: .name, ascending: true, recentlyViewed: [])
        #expect(groups.map(\.title) == ["#", "A", "B"])
    }

    @Test func groupingByDateDropsEmptyBucketsAndPutsTodayFirst() {
        let now = ISO8601DateFormatter().string(from: Date())
        let items = [leaf("old", "Old"), leaf("new", "New", updated: now)]
        let groups = LibraryOrdering.grouped(items, by: .updatedAt, ascending: false, recentlyViewed: [])
        #expect(groups.map(\.title) == ["Today", "Older"])
        #expect(groups.first?.items.map(\.id) == ["new"])
    }
}
