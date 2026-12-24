import SwiftUI
import PinkhaCore
import PinkhaRichText

/// Lines only the editor shows: they are on no page, in no shared file.
/// Named as such, so that it is never mistaken for text others will read.
struct CommentRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    private var ink: Color { cb.themeForegroundColor ?? .primary }

    var body: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        VStack(alignment: .leading, spacing: 0) {
            Label("Comment", systemImage: "eye.slash")
                .font(.pinkha(.body).weight(.semibold))
                .foregroundStyle(ink)
                .accessibilityHint(Text("Only you see it: it is never shared or published."))
            BlockTextEditor(
                block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                placeholder: String(localized: "Comment…"),
                baseFont: typography.resolvedFont(theme: theme, size: size),
                extraAttrs: [.foregroundColor: UIColor(ink).withAlphaComponent(commentInkStrength)],
                convertible: false,
                isCode: true,
                cb: cb)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(ink.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                .allowsHitTesting(false)
        )
        .padding(.vertical, 4)
    }
}
