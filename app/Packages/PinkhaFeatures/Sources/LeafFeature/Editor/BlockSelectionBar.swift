import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── Actions on the selected blocks ────────────────────────────────────────────

/// A block type the bar offers, with the look `NewBlockType` gives it in every
/// other menu. A divider holds no text, so it is not one of them.
private struct SelectableKind: Identifiable {
    let kind: BlockKindFfi
    let type: NewBlockType
    var id: String { type.id }

    static var all: [SelectableKind] {
        [
            SelectableKind(kind: .text, type: .text),
            SelectableKind(kind: .heading1, type: .title1),
            SelectableKind(kind: .heading2, type: .title2),
            SelectableKind(kind: .heading3, type: .title3),
            SelectableKind(kind: .quote, type: .quote),
            SelectableKind(kind: .callout, type: .callout),
            SelectableKind(kind: .todo, type: .todo),
            SelectableKind(kind: .bulleted, type: .bulleted),
            SelectableKind(kind: .numbered, type: .numbered),
        ]
    }
}

/// The glass capsule shown at the bottom of a leaf in selection mode. Without
/// a selection it says what to do; with one, it holds the actions.
struct BlockSelectionBar: View {
    let selectedCount: Int
    /// Blocks the last action could not apply to, until the next one.
    let skippedCount: Int
    let onAction: (BlockSelectionActionFfi) -> Void

    var body: some View {
        VStack(spacing: 8) {
            if skippedCount > 0 {
                Text("\(skippedCount) blocks left unchanged")
                    .font(.subheadline.weight(.medium))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .glassEffect(.regular, in: .capsule)
                    .accessibilityIdentifier("selection-skipped")
                    .transition(.opacity)
            }
            Group {
                if selectedCount == 0 {
                    Text("Tap blocks to select them, hold one to move it")
                        .font(.subheadline)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 20)
                        .frame(minHeight: 54)
                } else {
                    actions
                }
            }
            .glassEffect(.regular.interactive(), in: .capsule)
        }
        .foregroundStyle(.primary)
        .tint(.primary)
        .animation(.easeInOut(duration: 0.2), value: selectedCount == 0)
        .animation(.easeInOut(duration: 0.2), value: skippedCount)
    }

    private var actions: some View {
        HStack(spacing: 0) {
            Menu {
                ForEach(SelectableKind.all) { option in
                    Button { onAction(.changeKind(kind: option.kind)) } label: {
                        menuLabel(option.type.displayName, image: BlockRowView.neutralIcon(option.type.icone))
                    }
                }
            } label: { icon("arrow.triangle.2.circlepath") }
                .accessibilityLabel("Change to")
            colorMenu(icon: "paintpalette", label: "Color") { .setTextColor(color: $0) }
            colorMenu(icon: "highlighter", label: "Background") { .setBackgroundColor(color: $0) }
            button("arrow.left.to.line", "Outdent", .outdent)
            button("arrow.right.to.line", "Indent", .indent)
            button("plus.square.on.square", "Duplicate", .duplicate)
            Button(role: .destructive) { onAction(.delete) } label: {
                icon("trash").foregroundStyle(.red)
            }
            .accessibilityLabel("Delete selected blocks")
        }
        .buttonStyle(.plain)
        // Opened from the bottom, a menu lists its first entry last.
        .menuOrder(.fixed)
        .padding(.horizontal, 6)
    }

    private func button(_ systemName: String, _ label: LocalizedStringKey,
                        _ action: BlockSelectionActionFfi) -> some View {
        Button { onAction(action) } label: { icon(systemName) }
            .accessibilityLabel(label)
    }

    private func colorMenu(icon systemName: String, label: LocalizedStringKey,
                           action: @escaping (String?) -> BlockSelectionActionFfi) -> some View {
        Menu {
            Button { onAction(action(nil)) } label: {
                menuLabel("Default", image: BlockRowView.neutralIcon("circle.dashed"))
            }
            ForEach(BlockColorOption.palette) { option in
                Button { onAction(action(option.name)) } label: {
                    menuLabel(option.displayName, image: option.swatchImage)
                }
            }
        } label: { icon(systemName) }
            .accessibilityLabel(label)
    }

    /// Images with their colour in the pixels: iOS 26 menus re-tint symbols.
    private func menuLabel(_ title: LocalizedStringKey, image: UIImage) -> some View {
        Label { Text(title) } icon: { Image(uiImage: image) }
    }

    private func icon(_ systemName: String) -> some View {
        Image(systemName: systemName)
            .font(.title3.weight(.medium))
            .frame(width: 48, height: 54)
            .contentShape(Rectangle())
    }
}
