import SwiftUI
import PinkhaCore
import PinkhaRichText

// ── Footnote ──────────────────────────────────────────────────────────────────

/// The text of a footnote, after its label. The label goes back to the mark
/// in the text, as the mark comes here.
struct FootnoteRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let label: String
    let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    var body: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        HStack(alignment: .top, spacing: 8) {
            Button { cb.onOpenFootnoteMark?(label) } label: {
                Text(verbatim: label)
                    .font(.system(size: size * 0.85, weight: .bold))
                    .padding(.horizontal, 8)
                    .frame(minWidth: 32, minHeight: 32)
                    .background(Color.secondary.opacity(0.16), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaPress)
            .foregroundStyle(cb.themeForegroundColor ?? .primary)
            .accessibilityLabel(Text("Footnote \(label)"))
            .accessibilityHint(Text("Goes to its mark in the text."))
            BlockTextEditor(
                block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                placeholder: String(localized: "Footnote…"),
                baseFont: typography.resolvedFont(theme: theme, size: size),
                extraAttrs: typography.attributedAttributes(baseFontSize: size),
                convertible: false,
                cb: cb)
        }
        .padding(.vertical, 2)
    }
}
