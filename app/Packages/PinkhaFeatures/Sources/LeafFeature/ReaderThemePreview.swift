import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

/// The customize sheet's live preview, set by the leaf's own text renderer.
///
/// Each paragraph is a `RichTextEditor`, the view a Text block row uses, with
/// the same font, the same extra attributes and the same `readerTypography`
/// environment. The gap between two paragraphs is therefore the reader's —
/// half of `paragraphGap` below one, half above the next — and the PARAGRAPH
/// SPACING slider moves it here as it does on the page. A copy of the
/// rendering would drift from the page the first time one of them changed.
struct ReaderThemePreview: View {
    let typography: ReaderTypographyOverrides
    let fontScale: Double
    let theme: AppSettings.Theme
    let foreground: Color
    let paragraphs: [String]

    var body: some View {
        let baseSize = UIFont.preferredFont(forTextStyle: .body).pointSize * fontScale
        let extras = typography.attributedAttributes(baseFontSize: baseSize)
        // Bounded by the sheet, so it scrolls in itself: nothing in the
        // preview becomes unreachable when it is shorter than its text.
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Aa")
                    .font(Font(typography.resolvedFont(theme: theme, size: baseSize * 2.6)))
                    .foregroundStyle(foreground)
                ForEach(Array(paragraphs.enumerated()), id: \.offset) { _, paragraph in
                    RichTextEditor(
                        spans: .constant([InlineTextFfi(content: paragraph, styles: [])]),
                        isFocused: .constant(false),
                        baseFont: typography.resolvedFont(theme: theme, size: baseSize),
                        extraAttrs: extras.isEmpty ? nil : extras,
                        themeForegroundColor: UIColor(foreground))
                    .disabled(true)
                    .allowsHitTesting(false)
                }
            }
            .padding(.horizontal, typography.pageMargin)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .environment(\.readerTypography, typography)
        .environment(\.readerFontScale, fontScale)
        .accessibilityIdentifier("reader-theme-preview")
    }

    /// The leaf's own paragraphs when it has at least two, else the sample:
    /// with a single paragraph the PARAGRAPH SPACING slider shows nothing.
    /// Each is cut to an excerpt, so the first break between two paragraphs
    /// falls inside the bounded preview even at the widest spacing — a gap
    /// one has to scroll the preview to find is a gap one does not see move.
    static func paragraphs(fromLeafText text: String) -> [String] {
        let leaf = text.components(separatedBy: "\n\n")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        guard leaf.count >= 2 else { return sampleParagraphs }
        return leaf.prefix(maxParagraphs).map { excerpt($0) }
    }

    static let maxParagraphs = 6
    static let maxParagraphLength = 120

    /// The paragraph up to `maxParagraphLength` characters, cut after the
    /// last whole word and closed with an ellipsis.
    static func excerpt(_ paragraph: String) -> String {
        guard paragraph.count > maxParagraphLength else { return paragraph }
        let head = paragraph.prefix(maxParagraphLength)
        let cut = head.lastIndex(where: \.isWhitespace) ?? head.endIndex
        return head[..<cut].trimmingCharacters(in: .whitespacesAndNewlines) + "…"
    }

    /// One passage, split at its sentences: three short paragraphs, two
    /// breaks, all within the preview at the default size.
    static let sampleParagraphs: [String] = [
        "On the day I cast out my first demon, I hadn't set out to do that.",
        """
        Even when I started praying for the woman involved, I didn't think, \
        "A demon needs to be cast out of her."
        """,
        "But that is exactly what happened.",
    ]

    /// The preview's height in a sheet of the given height: a third of it,
    /// within bounds. At the medium detent it leaves more than half the sheet
    /// to the controls; at the large one it stops growing.
    static func height(inSheetOfHeight sheetHeight: CGFloat) -> CGFloat {
        min(240, max(110, sheetHeight * 0.3))
    }
}
