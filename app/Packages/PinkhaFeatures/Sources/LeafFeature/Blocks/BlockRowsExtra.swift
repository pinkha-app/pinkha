import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaRichText

// ── Quote ─────────────────────────────────────────────────────────────────────

public struct QuoteRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    public var body: some View {
        let baseSize = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        // Build an italic variant by routing through the user's
        // custom-or-theme font resolver, then adding the italic
        // symbolic trait. Falls back to italic system if neither
        // family has an italic face.
        let italic: UIFont = {
            let base = typography.resolvedFont(theme: theme, size: baseSize)
            let descriptor = base.fontDescriptor.withSymbolicTraits(.traitItalic)
                ?? base.fontDescriptor
            return UIFont(descriptor: descriptor, size: baseSize)
        }()
        HStack(alignment: .top, spacing: 0) {
            RoundedRectangle(cornerRadius: 2)
                .fill(Color.secondary.opacity(0.4))
                .frame(width: 3)
                .padding(.vertical, 6)
            BlockTextEditor(
                block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                placeholder: "Quote…",
                baseFont: italic,
                extraAttrs: typography.attributedAttributes(baseFontSize: baseSize),
                cb: cb)
            .padding(.leading, 14)
        }
        .padding(.vertical, 4)
    }
}

// ── Callout ───────────────────────────────────────────────────────────────────

public struct CalloutRowView: View {
    @Binding var block: EditableBlock
    let icon: String
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    @State private var emojiPickerOpen = false
    @State private var recentEmojis = loadRecentEmojis()
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    public var body: some View {
        // First-text-baseline alignment so the emoji sits right next
        // to the text's first line regardless of how many lines the
        // user types — icon stays "fixed" near the top, text grows
        // downwards on its own.
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Button {
                emojiPickerOpen = true
            } label: {
                IconView(icon: icon, size: 24)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.icon)
            // Reserve a fixed width so the text wrapping doesn't
            // jitter when the emoji glyph changes width (emojis vary
            // ~20-36 pt).
            .frame(width: 32, alignment: .center)

            CalloutText(block: $block, autoFocusId: $autoFocusId,
                        autoFocusOffset: $autoFocusOffset, cb: cb)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 16)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.secondary.opacity(0.05))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
        )
        .padding(.vertical, 8)
        .sheet(isPresented: $emojiPickerOpen) {
            EmojiPickerSheet(selection: icon, recents: recentEmojis) { emoji in
                recentEmojis = saveRecentEmoji(emoji)
                // Route via the VM so the change is registered on the undo stack.
                cb.onChangeIcon?(emoji)
            }
        }
    }
}

/// Extracted out of `CalloutRowView.body` so the `BlockTextEditor` call
/// can keep its own `@Environment` reads (font scale + theme + typo)
/// without falling foul of SwiftUI's `@ViewBuilder` restrictions on
/// `do { }` blocks.
private struct CalloutText: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    var body: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        let font = typography.resolvedFont(theme: theme, size: size)
        let attributes = typography.attributedAttributes(baseFontSize: size)
        BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                       placeholder: "Callout…",
                       placeholderTakesTextLayout: true,
                       baseFont: font,
                       extraAttrs: attributes,
                       cb: cb)
            .modifier(EmptyLineLayout(
                isEmpty: block.spans.allSatisfy(\.content.isEmpty),
                font: font,
                lineHeightMultiple: (attributes[.paragraphStyle] as? NSParagraphStyle)?.lineHeightMultiple ?? 0,
                inset: RichTextEditor.paragraphInsets(typography: typography, fontScale: fontScale).top))
    }
}

/// Gives an empty text the height and the baseline of one written line.
///
/// A text view without glyphs has no baseline of its own. The row aligns its
/// icon on that baseline, and stretched to make up for the wrong one: 77 pt
/// instead of 39, spilling over the title above.
private struct EmptyLineLayout: ViewModifier {
    let isEmpty: Bool
    let font: UIFont
    let lineHeightMultiple: CGFloat
    let inset: CGFloat

    private var lineHeight: CGFloat {
        font.lineHeight * (lineHeightMultiple > 0 ? lineHeightMultiple : 1)
    }

    func body(content: Content) -> some View {
        content
            .frame(minHeight: isEmpty ? lineHeight + 2 * inset : nil, alignment: .top)
            .alignmentGuide(.firstTextBaseline) { text in
                isEmpty ? inset + lineHeight + font.descender : text[.firstTextBaseline]
            }
    }
}

// ── Todo ──────────────────────────────────────────────────────────────────────

public struct TodoRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let cb: BlockCallbacks
    @Environment(AppSettings.self) private var settings
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    /// Extra text attributes applied when the item is checked (strikethrough + secondary color).
    private var checkedAttrs: [NSAttributedString.Key: Any]? {
        block.done ? [
            .strikethroughStyle: NSUnderlineStyle.single.rawValue,
            .foregroundColor: UIColor.secondaryLabel
        ] : nil
    }

    private var baseSize: CGFloat {
        UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
    }

    /// Merges the strikethrough-when-done attrs with the typography
    /// overrides so a checked Todo still gets the paragraph styling
    /// and kerning from Personnaliser.
    private var mergedAttrs: [NSAttributedString.Key: Any]? {
        var merged = typography.attributedAttributes(baseFontSize: baseSize)
        if let extra = checkedAttrs {
            for (k, v) in extra { merged[k] = v }
        }
        return merged.isEmpty ? nil : merged
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Button {
                cb.onToggleDone?()
            } label: {
                TaskBox(state: block.taskState, textSize: baseSize)
                    // Use the BlockCallbacks-supplied accent so a
                    // per-doc override (LeafView.effectiveAccentColor)
                    // wins over `settings.accentColor`. The callback's
                    // default is `Color.accentColor` for non-doc
                    // previews. `.foregroundStyle(.tint)` was failing
                    // to propagate through here in earlier tests, so
                    // we plumb an explicit value instead.
                    .foregroundStyle(block.taskState == " " ? Color.secondary : cb.accentColor)
            }
            .buttonStyle(.pinkhaPress)
            .padding(.top, 8)
            .accessibilityLabel(Text("Task"))
            .accessibilityValue(TaskState(rawValue: block.taskState).map { Text($0.label) } ?? Text(verbatim: block.taskState))
            BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                           placeholder: "To do…",
                           baseFont: typography.resolvedFont(theme: theme, size: baseSize),
                           extraAttrs: mergedAttrs,
                           cb: cb)
        }
        .padding(.vertical, 2)
    }
}
