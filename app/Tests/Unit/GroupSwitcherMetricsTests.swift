import CoreGraphics
import Testing
@testable import RecentsFeature

@Suite("The Desk capsule")
struct GroupSwitcherMetricsTests {
    @Test func aRowThatDoesNotFillItsCapsuleIsCentred() {
        #expect(GroupSwitcherMetrics.centringOffset(rowWidth: 86, in: 96) == 5)
    }

    @Test func aRowThatOverflowsStartsAtTheEdge() {
        #expect(GroupSwitcherMetrics.centringOffset(rowWidth: 300, in: 180) == 0)
    }
}
