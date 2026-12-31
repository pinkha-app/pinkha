import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── Actions on the selected blocks ────────────────────────────────────────────

/// The glass capsule shown at the bottom of a leaf in selection mode. Without
/// a selection it says what to do; with one, it holds the actions.
struct BlockSelectionBar: View {
    let selectedCount: Int
    /// Blocks the last action could not apply to, until the next one.
    let skippedCount: Int
    /// Blocks just copied, until the next action.
    let copiedCount: Int
    let onAction: (BlockSelectionActionFfi) -> Void
    let onCopy: () -> Void

    @ScaledMetric(relativeTo: .title3) private var iconWidth: CGFloat = 48

    var body: some View {
        VStack(spacing: 8) {
            if skippedCount > 0 {
                note(Text("\(skippedCount) blocks left unchanged"), id: "selection-skipped")
            } else if copiedCount > 0 {
                note(Text("\(copiedCount) blocks copied"), id: "selection-copied")
            }
            Group {
                if selectedCount == 0 {
                    Text("Tap blocks to select them, hold one to move it")
                        .font(.pinkha(.subheadline))
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 20)
                        .frame(minHeight: 54)
                } else {
                    actions
                }
            }
            .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 27))
        }
        .foregroundStyle(.primary)
        .tint(.primary)
        .animation(.easeInOut(duration: 0.2), value: selectedCount == 0)
        .animation(.easeInOut(duration: 0.2), value: skippedCount)
        .animation(.easeInOut(duration: 0.2), value: copiedCount)
    }

    private func note(_ text: Text, id: String) -> some View {
        text
            .font(.pinkha(.subheadline).weight(.medium))
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .glassEffect(.regular, in: .capsule)
            .accessibilityIdentifier(id)
            .transition(.opacity)
    }

    /// One row, or two with a large text: every icon stays on screen.
    private var actions: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 0) { typeActions; copyActions }
            VStack(spacing: 0) {
                HStack(spacing: 0) { typeActions }
                HStack(spacing: 0) { copyActions }
            }
        }
        .buttonStyle(.plain)
        // Opened from the bottom, a menu lists its first entry last.
        .menuOrder(.fixed)
        .padding(.horizontal, 6)
    }

    @ViewBuilder
    private var typeActions: some View {
        Menu {
            ForEach(NewBlockType.convertible) { type in
                Button {
                    if let kind = type.blockKind { onAction(.changeKind(kind: kind)) }
                } label: {
                    menuLabel(type.displayName, image: BlockRowView.neutralIcon(type.icone))
                }
            }
        } label: { icon("arrow.triangle.2.circlepath") }
            .accessibilityLabel("Change to")
        colorMenu(icon: "paintpalette", label: "Color") { .setTextColor(color: $0) }
        colorMenu(icon: "highlighter", label: "Background") { .setBackgroundColor(color: $0) }
    }

    @ViewBuilder
    private var copyActions: some View {
        button("arrow.left.to.line", "Outdent", .outdent)
        button("arrow.right.to.line", "Indent", .indent)
        button("plus.square.on.square", "Duplicate", .duplicate)
        Button(action: onCopy) { icon("doc.on.doc") }
            .accessibilityLabel("Copy")
        Button(role: .destructive) { onAction(.delete) } label: {
            icon("trash").foregroundStyle(.red)
        }
        .accessibilityLabel("Delete selected blocks")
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
            .font(.pinkha(.title3).weight(.medium))
            // Eight of them have to fit an iPhone.
            .frame(minWidth: 40, maxWidth: iconWidth, minHeight: 54)
            .contentShape(Rectangle())
    }
}
