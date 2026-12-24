import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── Raw Markdown block ───────────────────────────────────────────────────────

/// Markdown Pinkha does not interpret, shown as the source it is.
///
/// Deliberately not editable: the vault writes these bytes back to the file
/// as they were read, and the only way to guarantee that is to give the
/// editor nothing to change. Text can still be selected and copied.
struct RawBlockRowView: View {
    let markdown: String
    let cb: BlockCallbacks
    @Environment(\.readerFontScale) private var fontScale

    private var ink: Color { cb.themeForegroundColor ?? .primary }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label {
                Text("Markdown")
            } icon: {
                Image(systemName: "chevron.left.forwardslash.chevron.right")
                    .accessibilityHidden(true)
            }
            .font(.pinkha(.subheadline).weight(.semibold))
            .foregroundStyle(ink)

            Text(verbatim: markdown)
                .font(.system(size: UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale, design: .monospaced))
                .foregroundStyle(ink)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(Color.secondary.opacity(0.08))
                )
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
        .accessibilityHint(Text("Read-only Markdown kept as written."))
    }
}

// ── Block from a newer version ───────────────────────────────────────────────

/// A block variant this build cannot read. It stays in the leaf, untouched,
/// and is saved back as it came; the row only says that something is there.
struct UnknownBlockRowView: View {
    let variantName: String?

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "questionmark.square.dashed")
                .accessibilityHidden(true)
            if let variantName {
                Text("This block (\(variantName)) needs a newer version of Pinkha.")
            } else {
                Text("This block needs a newer version of Pinkha.")
            }
        }
        .font(.pinkha(.body))
        .foregroundStyle(.primary)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(Color.secondary.opacity(0.3), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
        )
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}
