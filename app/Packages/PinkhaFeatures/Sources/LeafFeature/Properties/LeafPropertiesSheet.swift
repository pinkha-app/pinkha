import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI

/// Every property of the leaf's row, the empty ones included, each edited in
/// place. Read only when the leaf or its book is locked.
struct LeafPropertiesSheet: View {
    @Bindable var vm: LeafViewModel
    /// What was edited and is not written yet.
    @State private var drafts: [String: PropertyValueFfi] = [:]
    @State private var isPickingPublishDate = false
    @Environment(\.dismiss) private var dismiss

    /// A pause in the typing: one write for a word, not one for a letter.
    private static let typingPause: Duration = .milliseconds(500)

    private var isLocked: Bool { vm.locked || vm.properties?.row?.isLocked == true }

    var body: some View {
        NavigationStack {
            List {
                if let properties = vm.properties {
                    Section {
                        ForEach(properties.cells) { cell in
                            if isLocked {
                                line(PropertyIcon(cell.property.propertyType), Text(verbatim: cell.property.name)) {
                                    LeafPropertyValue(cell: cell)
                                }
                            } else {
                                PropertyInputRow(property: cell.property, value: draft(of: cell),
                                                 computedText: cell.text() ?? "")
                            }
                        }
                    } footer: {
                        if isLocked { Text("Unlock to change the properties.") }
                    }
                    if let date = properties.publishedAt {
                        Section { publishDate(date) }
                    }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Properties")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.tint(.primary)
                }
            }
        }
        .task(id: drafts) {
            // A cancelled wait throws: the next keystroke has its own.
            guard (try? await Task.sleep(for: Self.typingPause)) != nil else { return }
            save()
        }
        .onDisappear(perform: save)
        .sheet(isPresented: $isPickingPublishDate) {
            LeafPublishDateSheet(createdAt: vm.createdAt, publishedAt: vm.publishedAt,
                                 onSave: { vm.savePublishedAt($0) })
                .presentationDetents([.medium, .large])
        }
        .pinkhaSoftScrollEdges()
    }

    @ViewBuilder
    private func publishDate(_ stored: String) -> some View {
        let shown = Text(verbatim: PropertyDate(stored: stored)?.text() ?? stored)
        if isLocked {
            line(PropertyIcon(symbol: "paperplane"), Text("Published")) { shown }
        } else {
            Button { isPickingPublishDate = true } label: {
                line(PropertyIcon(symbol: "paperplane"), Text("Published")) { shown }
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    private func line(_ icon: PropertyIcon, _ name: Text, @ViewBuilder value: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            icon
            VStack(alignment: .leading, spacing: 4) {
                name
                    .font(.pinkha(.subheadline).weight(.medium))
                    .foregroundStyle(Color.pinkhaLabelSecondary)
                value()
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .combine)
    }

    private func draft(of cell: LeafProperties.Cell) -> Binding<PropertyValueFfi> {
        Binding(get: { drafts[cell.id] ?? cell.value }, set: { drafts[cell.id] = $0 })
    }

    private func save() {
        for (id, value) in drafts { vm.saveProperty(id: id, value: value) }
    }
}
