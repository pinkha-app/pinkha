import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── What the leaf and the Customize Theme preview share ──────────────────────
//
// The preview used to set its own paragraphs with `RichTextEditor` alone: no
// block rows, no list, no row insets. At the same settings a callout became a
// plain paragraph and the gap between paragraphs was a third of the leaf's.
// Everything that places a block on the page now lives here, and both the
// leaf's `documentList` and `ReaderThemePreview` are built from it.

enum LeafBlockMetrics {
    static let indentStep: CGFloat = 24
}

/// One block as the leaf lays it out: indentation by depth, then the block's
/// own row view. `accessory` is the selection button in the leaf's edit mode.
struct LeafBlockRow<Accessory: View>: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    /// The block's number when it is a numbered item (`numberedListOrdinal`).
    var ordinal: Int? = nil
    /// `enclosingBars`: the bar of a quote or a callout runs along what it holds.
    var bars: [ContainerBar] = []
    /// False renders the block as a locked leaf does: no placeholder in an
    /// empty block, nothing editable.
    let editable: Bool
    let interactive: Bool
    /// Off in selection mode: the long press that opens the menu is the one
    /// that lifts the block to move it.
    var offersMenu = true
    /// The surface drawn under the block in selection mode.
    var card: Color?
    @ViewBuilder let accessory: Accessory

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            accessory
            BlockRowView(block: $block, autoFocusId: $autoFocusId,
                         autoFocusOffset: $autoFocusOffset, ordinal: ordinal, cb: cb,
                         offersMenu: offersMenu)
                .disabled(!editable)
                .allowsHitTesting(interactive)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background {
                    if let card {
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(card)
                            .padding(.vertical, 1)
                            .padding(.horizontal, -8)
                    }
                }
                // The Rust domain nests blocks in `Block.children`; the editor
                // flattens the tree and shifts each level by the same step. A
                // spacer here counted the stack's own spacing once more, for
                // the first level only.
                .padding(.leading, CGFloat(block.depth) * LeafBlockMetrics.indentStep)
                .background(alignment: .leading) {
                    ForEach(bars, id: \.self) { bar in
                        Rectangle()
                            .fill(bar.calloutKind.map { CalloutLook(kind: $0).color } ?? Color.secondary.opacity(0.4))
                            .frame(width: 3)
                            .padding(.leading, CGFloat(bar.depth) * LeafBlockMetrics.indentStep)
                    }
                    .accessibilityHidden(true)
                }
        }
    }
}

/// The list row around every block: no background (the theme's paper shows
/// through), no separator, no vertical inset, the page margin on each side.
struct LeafBlockRowChrome: ViewModifier {
    let margin: CGFloat

    func body(content: Content) -> some View {
        content
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 0, leading: margin, bottom: 0, trailing: margin))
    }
}

/// The list holding the blocks.
struct LeafBlockListStyle: ViewModifier {
    func body(content: Content) -> some View {
        content
            .listStyle(.plain)
            // A plain List pads every row to 44 pt. A one-line paragraph is
            // ~20 pt tall, so short paragraphs sat ~24 pt apart and long ones
            // 10 pt — and PARAGRAPH SPACING could never go below that. Rows
            // hug their content; the gap is the text view's own inset.
            .environment(\.defaultMinListRowHeight, 0)
            .scrollContentBackground(.hidden)
    }
}

/// The reader settings every block row reads from the environment.
struct ReaderRenderingEnvironment: ViewModifier {
    let theme: AppSettings.Theme
    let fontScale: Double
    let typography: ReaderTypographyOverrides

    func body(content: Content) -> some View {
        content
            .environment(\.readerTheme, theme)
            .environment(\.readerFontScale, fontScale)
            .environment(\.readerTypography, typography)
    }
}

extension ReaderTypographyOverrides {
    /// A leaf's stored settings, as its block rows receive them.
    init(_ settings: LeafReaderSettings) {
        self.init(
            bold: settings.bold,
            lineSpacingMultiple: settings.lineSpacing,
            paragraphSpacing: settings.paragraphSpacing,
            letterSpacing: settings.letterSpacing,
            wordSpacing: settings.wordSpacing,
            marginScale: settings.marginScale,
            justify: settings.justify,
            customLayoutEnabled: settings.customLayoutEnabled,
            fontFamily: settings.fontFamily)
    }
}

extension BlockCallbacks {
    /// The same block rendered, nothing it can change: the colours, the
    /// direction and the child-page titles are kept, every action is inert.
    var readOnly: BlockCallbacks {
        var copy = BlockCallbacks.inert
        copy.accentColor = accentColor
        copy.themeForegroundColor = themeForegroundColor
        copy.keyboardAppearance = keyboardAppearance
        copy.effectiveTextDirection = effectiveTextDirection
        copy.resolveLinkedLeaf = resolveLinkedLeaf
        copy.loadSection = loadSection
        return copy
    }

    static var inert: BlockCallbacks {
        BlockCallbacks(onSave: {}, onSaveSpans: { _ in }, onDelete: {}, onNewBlock: { _ in })
    }
}
