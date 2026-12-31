import CoreGraphics
import Testing
@testable import LeafFeature

@Suite("The top bar of a leaf gathers into its lock")
struct BarGatheringTests {
    private let end: CGFloat = 2000

    /// The first offset is where the leaf opened.
    private func after(_ offsets: [CGFloat], byFinger: Bool = true) -> BarGathering {
        var bar = BarGathering()
        bar.scrolled(to: offsets[0], end: end, byFinger: false)
        for offset in offsets.dropFirst() { bar.scrolled(to: offset, end: end, byFinger: byFinger) }
        return bar
    }

    @Test func gathersAsSoonAsTheScrollDownIsMeant() {
        #expect(!after([0, 10]).isGathered)
        #expect(!after([100, 104]).isGathered)
        #expect(after([0, 20]).isGathered)
        #expect(after([500, 507]).isGathered)
    }

    @Test func spreadsOnAScrollUpThatIsMoreThanAHesitation() {
        #expect(after([0, 300, 285, 300]).isGathered)
        #expect(!after([0, 300, 279]).isGathered)
        // Counted from the lowest place reached, not from where it gathered.
        #expect(!after([0, 300, 600, 575]).isGathered)
    }

    @Test func theTopAlwaysSpreadsIt() {
        var bar = after([0, 300])
        bar.scrolled(to: 4, end: end, byFinger: false)
        #expect(!bar.isGathered)
    }

    @Test func aScrollNobodyDrivesGathersNothing() {
        #expect(!after([0, 300, 600], byFinger: false).isGathered)
        // Nor does it count for the scroll that follows it.
        var bar = after([0, 600], byFinger: false)
        bar.scrolled(to: 603, end: end, byFinger: true)
        #expect(!bar.isGathered)
    }

    @Test func theBounceAtTheEndIsNoScrollUp() {
        #expect(after([1800, 2000, 2090, 2000]).isGathered)
    }

    /// Scrolling up to rows never drawn: they are taller than the list guessed.
    @Test func aCorrectedHeightIsNoScroll() {
        var bar = after([0, 1000])
        for offset in [CGFloat(990), 978] { bar.scrolled(to: offset, end: end, byFinger: true) }
        #expect(!bar.isGathered)
        bar.scrolled(to: 1270, end: end + 300, byFinger: true)
        #expect(!bar.isGathered)
        for offset in [CGFloat(1262), 1240] { bar.scrolled(to: offset, end: end + 300, byFinger: true) }
        #expect(!bar.isGathered)
        // Nor does it hide the scroll down that follows.
        for offset in [CGFloat(1243), 1248] { bar.scrolled(to: offset, end: end + 300, byFinger: true) }
        #expect(bar.isGathered)
    }

    @Test func aLeafThatDoesNotScrollKeepsItsBar() {
        var bar = BarGathering()
        for offset in [CGFloat(0), 40, 80, 0] {
            bar.scrolled(to: offset, end: -200, byFinger: true)
            #expect(!bar.isGathered)
        }
    }

    @Test @MainActor func theBlurClimbsToTheStatusBarWithTheBar() {
        let bar = CGRect(x: 0, y: 62, width: 402, height: 54)
        #expect(SteadyScrollEdges.topBand(over: bar, share: 1) == bar)
        #expect(SteadyScrollEdges.topBand(over: bar, share: 0).maxY == bar.minY)
        #expect(SteadyScrollEdges.topBand(over: bar, share: 0.5).maxY == bar.maxY - 27)
        // A spring goes past both ends: the blur does not.
        #expect(SteadyScrollEdges.topBand(over: bar, share: 1.1) == bar)
    }
}
