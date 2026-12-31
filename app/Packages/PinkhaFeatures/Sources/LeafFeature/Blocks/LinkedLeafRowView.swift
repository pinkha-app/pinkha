import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// The leaf a block leads to, as the block shows it.
struct LinkedLeaf: Equatable {
    let title: String
    let icon: String?
    let updatedAt: String
    /// Created in the leaf that shows it, not filed elsewhere.
    let isNested: Bool

    init?(id: String, shownIn parent: String, api: PinkhaApi) {
        guard let leaf = try? api.getLeafMeta(id: id) else { return nil }
        title = leaf.titlePlain
        icon = leaf.icon
        updatedAt = leaf.updatedAt
        isNested = leaf.parentLeafId == parent
    }
}

/// A leaf inside a leaf, drawn as a row of the Library. The end of the row
/// tells the two kinds apart: a chevron for a leaf created here, an arrow in a
/// square for a link to a leaf filed elsewhere.
struct LinkedLeafRowView: View {
    let leafId: String
    let cb: BlockCallbacks

    @State private var leaf: LinkedLeaf?

    var body: some View {
        HStack(spacing: 8) {
            LeafRowLabel(icon: leaf?.icon, title: leaf?.title ?? "", dateIso: leaf?.updatedAt)
                .foregroundStyle(ink)
            Image(systemName: leaf?.isNested == true ? "chevron.right" : "arrow.up.right.square")
                .font(.pinkha(leaf?.isNested == true ? .footnote : .body).weight(.semibold))
                .foregroundStyle(ink.opacity(0.4))
                .accessibilityLabel(Text(leaf?.isNested == true ? "Leaf in this leaf" : "Link to a leaf"))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        // Ink on the paper of the theme; in dark, the grey of the Library.
        .background(ink.opacity(0.07), in: .rect(cornerRadius: 20, style: .continuous))
        .padding(.vertical, 3)
        .contentShape(.rect)
        // Goes before whatever a locked leaf switches off above it.
        .highPriorityGesture(TapGesture().onEnded { cb.onOpenInternalLeaf?(leafId) })
        .onAppear { leaf = cb.resolveLinkedLeaf?(leafId) }
    }

    private var ink: Color { cb.themeForegroundColor ?? .primary }
}
