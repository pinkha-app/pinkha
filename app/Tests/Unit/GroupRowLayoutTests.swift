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

    /// Short or long, a name's pill answers a touch by the same proportion.
    @Test(arguments: [54.0, 190])
    func thePillSwellsInProportionToItsName(_ rest: CGFloat) {
        for lift in [GroupSwitcherMetrics.contactLift, GroupSwitcherMetrics.shrunkLift, 1] {
            #expect(GroupSwitcherMetrics.lensWidth(around: rest, lift: lift, isSliding: false) == rest * lift)
        }
    }

    @Test func thePillIsAMagnifyingGlassOnlyWhileTheNamesSlide() {
        let lift = GroupSwitcherMetrics.lift
        let width = GroupSwitcherMetrics.lensWidth(around: 54, lift: lift, isSliding: true)
        #expect(abs(width - GroupSwitcherMetrics.minimumLensWidth) < 0.001)
        #expect(GroupSwitcherMetrics.lensWidth(around: 190, lift: lift, isSliding: true) == 190 * lift)
    }
}
