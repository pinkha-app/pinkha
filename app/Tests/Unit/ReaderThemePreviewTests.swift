import Testing
import SwiftUI
import UIKit
import PinkhaCore
import PinkhaFFI
@testable import PinkhaRichText
@testable import LeafFeature

/// The customize sheet's preview must show what the PARAGRAPH SPACING slider
/// changes — so at least two paragraphs — and space them with the reader's
/// own functions rather than a copy of them.
/// Main actor: the functions under test are statics of `View` types.
@MainActor
@Suite("Customize sheet — the preview's sample and spacing")
struct ReaderThemePreviewTests {

    private func text(_ t: String) -> EditableBlock {
        let spans = t.isEmpty ? [] : [InlineTextFfi(content: t, styles: [])]
        return EditableBlock(id: UUID().uuidString, content: .text(spans), spans: spans, done: false)
    }

    private func callout(_ t: String) -> EditableBlock {
        let spans = [InlineTextFfi(content: t, styles: [])]
        return EditableBlock(id: UUID().uuidString, content: .quote(icon: "💡", text: spans),
                             spans: spans, done: false)
    }

    @Test func theSampleIsThreeTextBlocks() {
        let blocks = ReaderPreviewContent.sampleBlocks
        #expect(blocks.count == 3, "three paragraphs, two gaps")
        #expect(blocks.allSatisfy { if case .text = $0.content { !$0.plainText.isEmpty } else { false } })
    }

    @Test func theLeafsOpeningBlocksAreTakenAsTheyAre() throws {
        // A callout, an empty block, three paragraphs, then more.
        let leaf = [callout("Note"), text(""), text("One."), text("Two."), text("Three."), text("Four.")]
        let opening = try #require(ReaderPreviewContent.openingBlocks(of: leaf))
        #expect(opening.map(\.id) == leaf.prefix(5).map(\.id),
                "everything up to the third paragraph, the empty block included")
    }

    @Test func aShortLeafShowsWhatItHas() {
        let leaf = [text("Only one."), text("")]
        #expect(ReaderPreviewContent.openingBlocks(of: leaf)?.count == 2)
    }

    @Test func aLeafWithoutTextFallsBackToTheSample() {
        #expect(ReaderPreviewContent.openingBlocks(of: []) == nil)
        #expect(ReaderPreviewContent.openingBlocks(of: [text(""), text("  ")]) == nil)
        let content = ReaderPreviewContent.leaf(blocks: [text("")], locked: false, callbacks: { _ in .inert })
        #expect(content.blocks.map(\.plainText) == ReaderPreviewContent.sampleParagraphs)
    }

    @Test func theOpeningIsCapped() {
        let leaf = (0..<40).map { _ in text("") } + [text("Late.")]
        #expect(ReaderPreviewContent.openingBlocks(of: leaf) == nil,
                "no text within the first blocks: the sample")
    }

    @Test func thePreviewMirrorsTheLeafsLock() {
        let leaf = [text("One."), text("Two.")]
        #expect(ReaderPreviewContent.leaf(blocks: leaf, locked: false, callbacks: { _ in .inert }).editable)
        #expect(!ReaderPreviewContent.leaf(blocks: leaf, locked: true, callbacks: { _ in .inert }).editable)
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
            scope: .leaf,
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
