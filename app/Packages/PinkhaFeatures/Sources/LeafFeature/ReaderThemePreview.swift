import SwiftUI
import PinkhaCore
import PinkhaFFI

/// What the Customize Theme preview shows: the leaf's first blocks, or the
/// sample when there is no leaf (Settings → Rendering) or no prose in it.
public struct ReaderPreviewContent {
    let blocks: [EditableBlock]
    /// Mirrors the leaf's lock: an unlocked leaf shows its empty blocks with
    /// their placeholder, a locked one without, and the preview must too.
    let editable: Bool
    let callbacks: (EditableBlock) -> BlockCallbacks

    /// The leaf's opening blocks, as they are, empty ones included — they are
    /// part of the spacing the reader sees. Read-only copies of the leaf's own
    /// callbacks keep its colours, direction and child-page titles.
    static func leaf(blocks: [EditableBlock], locked: Bool,
                     callbacks: @escaping (EditableBlock) -> BlockCallbacks) -> ReaderPreviewContent {
        guard let opening = openingBlocks(of: blocks) else { return .sample }
        return ReaderPreviewContent(blocks: opening, editable: !locked,
                                    callbacks: { callbacks($0).readOnly })
    }

    static var sample: ReaderPreviewContent {
        ReaderPreviewContent(blocks: sampleBlocks, editable: false, callbacks: { _ in .inert })
    }

    /// Enough blocks for `paragraphsWanted` Text paragraphs — two gaps
    /// between paragraphs, which is what PARAGRAPH SPACING changes — and
    /// everything before and between them: callouts, headings, empty blocks.
    /// `nil` when no block in reach has any text.
    static func openingBlocks(of blocks: [EditableBlock],
                              paragraphsWanted: Int = 3,
                              maxBlocks: Int = 12) -> [EditableBlock]? {
        var opening: [EditableBlock] = []
        var paragraphs = 0
        var hasText = false
        for block in blocks.prefix(maxBlocks) {
            opening.append(block)
            guard !block.plainText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else { continue }
            hasText = true
            if case .text = block.content {
                paragraphs += 1
                if paragraphs == paragraphsWanted { break }
            }
        }
        return hasText ? opening : nil
    }

    /// One passage, split at its sentences: three Text blocks, two gaps.
    static let sampleParagraphs: [String] = [
        "On the day I cast out my first demon, I hadn't set out to do that.",
        """
        Even when I started praying for the woman involved, I didn't think, \
        "A demon needs to be cast out of her."
        """,
        "But that is exactly what happened.",
    ]

    static var sampleBlocks: [EditableBlock] {
        sampleParagraphs.enumerated().map { index, paragraph in
            let spans = [InlineTextFfi(content: paragraph, styles: [])]
            return EditableBlock(id: "reader-preview-sample-\(index)",
                                 content: .text(spans), spans: spans, done: false)
        }
    }
}

/// The Customize Theme preview: a list built like the leaf's own.
///
/// Same rows (`LeafBlockRow` → `BlockRowView`), same row chrome, same list
/// style, same rendering environment as `LeafView.documentList` — so a
/// callout is a callout, an empty block takes its line, and the gap between
/// two paragraphs is what the page shows. It is a separate list only because
/// it is read-only and bounded; nothing in how a block is laid out differs.
struct ReaderThemePreview: View {
    let typography: ReaderTypographyOverrides
    let fontScale: Double
    let theme: AppSettings.Theme
    let foreground: Color
    let content: ReaderPreviewContent

    var body: some View {
        let baseSize = UIFont.preferredFont(forTextStyle: .body).pointSize * fontScale
        // A List scrolls, so the bounded preview scrolls in itself and
        // nothing in it becomes unreachable.
        List {
            Text("Aa")
                .font(Font(typography.resolvedFont(theme: theme, size: baseSize * 2.6)))
                .foregroundStyle(foreground)
                .padding(.top, 12)
                .padding(.bottom, 4)
                .modifier(LeafBlockRowChrome(margin: typography.pageMargin))
            ForEach(Array(content.blocks.enumerated()), id: \.element.id) { index, block in
                LeafBlockRow(block: .constant(block),
                             autoFocusId: .constant(nil),
                             autoFocusOffset: .constant(nil),
                             cb: content.callbacks(block),
                             ordinal: content.blocks.numberedListOrdinal(at: index),
                             quoteDepths: content.blocks.enclosingQuoteDepths(at: index),
                             editable: content.editable,
                             interactive: false) { EmptyView() }
            }
            // On the ForEach, as in `LeafView.blockRows`.
            .modifier(LeafBlockRowChrome(margin: typography.pageMargin))
        }
        .modifier(LeafBlockListStyle())
        .modifier(ReaderRenderingEnvironment(theme: theme, fontScale: fontScale,
                                             typography: typography))
        .accessibilityIdentifier("reader-theme-preview")
    }

    /// The preview's height in a sheet of the given height: a third of it,
    /// within bounds. At the medium detent it leaves more than half the sheet
    /// to the controls; at the large one it stops growing. Taller (38 %,
    /// 320 pt) pushed the Customize switch and the size slider out of reach;
    /// the preview scrolls instead.
    static func height(inSheetOfHeight sheetHeight: CGFloat) -> CGFloat {
        min(240, max(110, sheetHeight * 0.3))
    }
}
