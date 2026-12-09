import Testing
import PinkhaFFI
@testable import LibraryFeature

/// PRO-236 — what the Duplicates screen sends to the Compost.
@Suite("Duplicate plan")
struct DuplicatePlanTests {

    private func member(_ id: String) -> DuplicateMemberFfi {
        DuplicateMemberFfi(
            id: id, createdAt: nil, updatedAt: "2026-12-09T10:00:00Z", shelfId: nil,
            isSubPage: false, pinned: false, hasNotionOrigin: false, differingBlocks: 0)
    }

    private func group(_ title: String, _ ids: [String]) -> DuplicateGroupFfi {
        DuplicateGroupFfi(title: title, members: ids.map(member))
    }

    @Test("by default each group keeps the copy Rust ranked first")
    func defaultsKeepTheFirst() {
        let groups = [group("A", ["a1", "a2", "a3"]), group("B", ["b1", "b2"])]
        let plan = DuplicatePlan.defaults(for: groups)
        #expect(plan.discards(in: groups[0]) == ["a2", "a3"])
        #expect(plan.discards(in: groups[1]) == ["b2"])
        #expect(plan.count(in: groups) == 3)
    }

    @Test("choosing another copy keeps it and composts the first")
    func anotherCopyCanBeKept() {
        let g = group("A", ["a1", "a2"])
        var plan = DuplicatePlan.defaults(for: [g])
        plan.keep[DuplicatePlan.key(of: g)] = "a2"
        #expect(plan.discards(in: g) == ["a1"])
    }

    @Test("an excluded group sends nothing to the Compost")
    func excludedGroupIsLeftAlone() {
        let g = group("A", ["a1", "a2"])
        var plan = DuplicatePlan.defaults(for: [g])
        plan.keep[DuplicatePlan.key(of: g)] = nil
        #expect(plan.discards(in: g).isEmpty)
        #expect(plan.count(in: [g]) == 0)
    }

    @Test("the kept copy is never in the discard list")
    func keptIsNeverDiscarded() {
        let g = group("A", ["a1", "a2", "a3"])
        let plan = DuplicatePlan.defaults(for: [g])
        #expect(!plan.discards(in: g).contains("a1"))
    }

    @Test("a group left out of the defaults (a near group) composts nothing")
    func groupsOutsideTheDefaultsAreLeftAlone() {
        let exact = group("A", ["a1", "a2"])
        let near = group("B", ["b1", "b2"])
        let plan = DuplicatePlan.defaults(for: [exact])
        #expect(plan.discards(in: near).isEmpty)
        #expect(plan.count(in: [exact, near]) == 1)
    }
}
