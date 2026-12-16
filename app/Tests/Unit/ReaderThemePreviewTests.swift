import Testing
import SwiftUI
import UIKit
import PinkhaCore
@testable import PinkhaRichText
@testable import LeafFeature

/// The customize sheet's preview must show what the PARAGRAPH SPACING slider
/// changes — so at least two paragraphs — and space them with the reader's
/// own functions rather than a copy of them.
/// Main actor: the functions under test are statics of `View` types.
@MainActor
@Suite("Customize sheet — the preview's sample and spacing")
struct ReaderThemePreviewTests {

    @Test func theSampleHasAtLeastTwoParagraphs() {
        #expect(ReaderThemePreview.sampleParagraphs.count >= 2)
        #expect(ReaderThemePreview.sampleParagraphs.allSatisfy { !$0.isEmpty })
    }

    @Test(arguments: ["", "   \n\n  ", "A single paragraph, nothing to space."])
    func underTwoLeafParagraphsFallsBackToTheSample(text: String) {
        let paragraphs = ReaderThemePreview.paragraphs(fromLeafText: text)
        #expect(paragraphs == ReaderThemePreview.sampleParagraphs)
        #expect(paragraphs.count >= 2)
    }

    @Test func theLeafsOwnParagraphsAreShownWhenThereAreTwo() {
        let paragraphs = ReaderThemePreview.paragraphs(fromLeafText: " First. \n\nSecond.\n\n\n\nThird.")
        #expect(paragraphs == ["First.", "Second.", "Third."])
    }

    @Test func aLineBreakInsideAParagraphDoesNotSplitIt() {
        // A Shift+Return line break stays in its block on the page.
        let paragraphs = ReaderThemePreview.paragraphs(fromLeafText: "One\nstill one\n\nTwo")
        #expect(paragraphs == ["One\nstill one", "Two"])
    }

    @Test func aLongParagraphIsCutAfterAWholeWord() {
        let long = String(repeating: "word ", count: 60)
        let excerpt = ReaderThemePreview.excerpt(long)
        #expect(excerpt.hasSuffix("word…"))
        #expect(excerpt.count <= ReaderThemePreview.maxParagraphLength + 1)
        #expect(ReaderThemePreview.excerpt("Short.") == "Short.")
        let paragraphs = ReaderThemePreview.paragraphs(fromLeafText: long + "\n\nSecond.")
        #expect(paragraphs == [excerpt, "Second."])
    }

    @Test func theSampleParagraphsFitWithoutBeingCut() {
        for paragraph in ReaderThemePreview.sampleParagraphs {
            #expect(ReaderThemePreview.excerpt(paragraph) == paragraph)
        }
    }

    @Test func aLongLeafIsCappedSoThePreviewStaysAnExcerpt() {
        let text = (1...20).map { "Paragraph \($0)." }.joined(separator: "\n\n")
        #expect(ReaderThemePreview.paragraphs(fromLeafText: text).count == ReaderThemePreview.maxParagraphs)
    }

    /// Every text block sits half a gap below its predecessor's half: the
    /// preview's paragraphs are `RichTextEditor`s, so this is what spaces them.
    @Test(arguments: [0.0, 0.6, 1.5], [false, true])
    func theRendererSpacesParagraphsByTheReadersGap(spacing: Double, custom: Bool) {
        let typography = ReaderTypographyOverrides(paragraphSpacing: spacing,
                                                   customLayoutEnabled: custom)
        let fontScale = 1.3
        let insets = RichTextEditor.paragraphInsets(typography: typography, fontScale: fontScale)
        let body = UIFont.preferredFont(forTextStyle: .body).pointSize * CGFloat(fontScale)
        #expect(abs(insets.top + insets.bottom - typography.paragraphGap(baseFontSize: body)) < 0.001)
        #expect(insets.top == insets.bottom)
    }

    @Test func thePageMarginFollowsTheSliderOnlyWithTheCustomLayout() {
        #expect(ReaderTypographyOverrides(marginScale: 0.5, customLayoutEnabled: false).pageMargin == 20)
        #expect(ReaderTypographyOverrides(marginScale: 0.5, customLayoutEnabled: true).pageMargin == 80)
    }

    @Test(arguments: [CGFloat(300), 420, 800, 1200])
    func thePreviewLeavesMostOfTheSheetToTheControls(sheetHeight: CGFloat) {
        let height = ReaderThemePreview.height(inSheetOfHeight: sheetHeight)
        #expect(height >= 110 && height <= 240)
        #expect(sheetHeight - height >= sheetHeight * 0.5)
    }

    @Test func theSheetPreviewsTheValuesBeingEdited() {
        let sheet = ReaderThemeCustomizationSheet(
            scope: .leaf(excerpt: ""),
            fontFamily: .constant("Georgia"), bold: .constant(true),
            lineSpacing: .constant(1.9), paragraphSpacing: .constant(1.2),
            letterSpacing: .constant(0.1), wordSpacing: .constant(0.2),
            marginScale: .constant(0.3), justify: .constant(true),
            customLayoutEnabled: .constant(true),
            canReset: false,
            previewBackground: .black, previewForeground: .white,
            onCommit: {}, onDiscard: {}, onReset: {})
        #expect(sheet.editedTypography == ReaderTypographyOverrides(
            bold: true, lineSpacingMultiple: 1.9, paragraphSpacing: 1.2,
            letterSpacing: 0.1, wordSpacing: 0.2, marginScale: 0.3,
            justify: true, customLayoutEnabled: true, fontFamily: "Georgia"))
    }
}
