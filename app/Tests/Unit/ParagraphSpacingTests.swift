import Testing
import UIKit
@testable import PinkhaCore

@Suite("Rendering — paragraph spacing, separate from line spacing")
struct ParagraphSpacingTests {

    @Test func theGapScalesWithTheTextSize() {
        let t = ReaderTypographyOverrides(paragraphSpacing: 0.5, customLayoutEnabled: true)
        #expect(t.paragraphGap(baseFontSize: 20) == 10)
        #expect(t.paragraphGap(baseFontSize: 40) == 20)
    }

    @Test func zeroMakesParagraphsTouch() {
        let t = ReaderTypographyOverrides(paragraphSpacing: 0, customLayoutEnabled: true)
        #expect(t.paragraphGap(baseFontSize: 17) == 0)
    }

    @Test func theDefaultKeepsTheFormerTenPoints() {
        // Custom layout off: the default gap, ≈ the 5 + 5 pt insets of before.
        let t = ReaderTypographyOverrides(paragraphSpacing: 0, customLayoutEnabled: false)
        let gap = t.paragraphGap(baseFontSize: 17)
        #expect(abs(gap - 10.2) < 0.01)
    }

    @Test func aLineBreakInsideABlockGetsNoParagraphGap() throws {
        let t = ReaderTypographyOverrides(lineSpacingMultiple: 1.2, paragraphSpacing: 1.0,
                                          customLayoutEnabled: true)
        let style = try #require(t.attributedAttributes(baseFontSize: 18)[.paragraphStyle]
                                 as? NSParagraphStyle)
        #expect(style.lineHeightMultiple == 1.2)
        #expect(style.paragraphSpacing == 0)
    }
}
