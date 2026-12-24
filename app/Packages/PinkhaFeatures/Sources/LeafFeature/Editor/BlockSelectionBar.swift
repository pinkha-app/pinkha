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
    let onAction: (BlockSelectionActionFfi) -> Void

    var body: some View {
        VStack(spacing: 8) {
            if skippedCount > 0 {
                Text("\(skippedCount) blocks left unchanged")
                    .font(.pinkha(.subheadline).weight(.medium))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .glassEffect(.regular, in: .capsule)
                    .accessibilityIdentifier("selection-skipped")
                    .transition(.opacity)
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
            .font(.pinkha(.title3).weight(.medium))
            .frame(width: 48, height: 54)
            .contentShape(Rectangle())
    }
}
