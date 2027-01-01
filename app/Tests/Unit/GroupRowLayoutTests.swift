import CoreGraphics
import Testing
@testable import RecentsFeature

@Suite("The row of group names")
struct GroupRowLayoutTests {
    private func layout(_ widths: [CGFloat], selected: Int = 0) -> GroupRowLayout {
        GroupRowLayout(
            nameWidths: widths, selected: selected, margin: 16, idealGap: 32, pillOverhang: 12, maxWidth: 200,
            minWidth: 96)
    }

    @Test func aLoneShortNameIsInTheMiddle() {
        let row = layout([46])
        #expect(row.capsuleWidth == 96)
        #expect(row.centers[0] + row.restingOffset(in: 96) == 48)
    }

    @Test func aRowThatOverflowsStartsAtTheEdge() {
        #expect(layout([80, 80, 80]).restingOffset(in: 200) == 0)
    }

    @Test func aNameTooLongIsCutShort() {
        let row = layout([500, 40])
        #expect(row.nameWidths[0] == row.longestName)
        #expect(row.longestName < 200)
    }
}
