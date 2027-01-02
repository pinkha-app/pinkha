import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import PinkhaRichText

/// `![[Leaf#Heading]]`, `![[Leaf#^block]]`: the passage itself, as its leaf
/// shows it. A tap opens it there.
struct LeafSectionCard: View {
    let url: String
    let cb: BlockCallbacks

    @Environment(\.isInsideSection) private var isInsideSection
    @State private var section: LeafSection?

    /// Past these, the reader opens the leaf: each row is a text view.
    private static let longestPassage = 40

    var body: some View {
        Button { cb.onOpenLeafLink?(url) } label: { card }
            .buttonStyle(.pinkhaRowPress)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(spokenLabel)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("leaf-section")
            .onAppear { section = cb.loadSection?(url) }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 8) {
            header
            // A passage that shows itself, or two that show each other, would
            // never end.
            if !isInsideSection, let section {
                if section.blocks.isEmpty {
                    Text("This passage is not in the leaf any more.")
                        .font(.pinkha(.body))
                        .foregroundStyle(ink)
                } else {
                    passage(section.blocks)
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(ink.opacity(0.06), in: .rect(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(ink.opacity(0.25)))
        .contentShape(.rect)
    }

    private var ink: Color { cb.themeForegroundColor ?? .primary }

    private var header: some View {
        HStack(spacing: 8) {
            if let icon = section?.icon { IconView(icon: icon, textStyle: .subheadline) }
            Text(source)
                .font(.pinkha(.body).weight(.semibold))
                .foregroundStyle(ink)
                .multilineTextAlignment(.leading)
            Spacer(minLength: 0)
            Image(systemName: "arrow.up.right.square")
                .font(.pinkha(.body))
                .foregroundStyle(ink.opacity(0.7))
        }
    }

    /// The leaf; and the heading when the passage does not begin with it.
    private var source: String {
        let leaf = section?.title.map { $0.isEmpty ? String(localized: "Untitled") : $0 }
            ?? String(localized: "In this leaf")
        guard let heading = section?.heading, isInsideSection || section?.blocks.isEmpty == true else { return leaf }
        return "\(leaf) › \(heading)"
    }

    private func passage(_ blocks: [EditableBlock]) -> some View {
        let shown = Array(blocks.prefix(Self.longestPassage))
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { index, block in
                LeafBlockRow(block: .constant(block), autoFocusId: .constant(nil), autoFocusOffset: .constant(nil),
                             cb: cb.readOnly,
                             ordinal: shown.numberedListOrdinal(at: index),
                             bars: shown.enclosingBars(at: index),
                             editable: false, interactive: false, offersMenu: false) { EmptyView() }
            }
            if blocks.count > shown.count {
                Text("Open the leaf to read the rest.")
                    .font(.pinkha(.body).weight(.semibold))
                    .foregroundStyle(ink)
                    .padding(.top, 8)
            }
        }
        .environment(\.isInsideSection, true)
    }

    private var spokenLabel: Text {
        let words = (section?.blocks ?? []).map { $0.spans.isEmpty ? $0.content.plainText : spokenText($0.spans) }
        return Text(([source] + words.filter { !$0.isEmpty }).joined(separator: ". "))
    }
}

extension EnvironmentValues {
    /// Whether the row is part of a passage shown in another leaf.
    @Entry var isInsideSection = false
}
