import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI

/// Every property of the leaf's row, the empty ones included, each edited in
/// place. Read only when the leaf is locked. A locked book keeps its options
/// as they are, not what its leaves say (#730).
struct LeafPropertiesSheet: View {
    @Bindable var vm: LeafViewModel
    /// What was edited and is not written yet.
    @State private var drafts: [String: PropertyValueFfi] = [:]
    @State private var isPickingPublishDate = false
    @Environment(\.dismiss) private var dismiss

    /// A pause in the typing: one write for a word, not one for a letter.
    private static let typingPause: Duration = .milliseconds(500)

    private var isLocked: Bool { vm.locked }
    private var isBookLocked: Bool { vm.properties?.row?.isLocked == true }

    var body: some View {
        NavigationStack {
            PinkhaList {
                if let properties = vm.properties {
                    Section {
                        ForEach(properties.cells) { cell in
                            if isLocked {
                                line(PropertyIcon(cell.property.propertyType), Text(verbatim: cell.property.name)) {
                                    LeafPropertyValue(cell: cell)
                                }
                            } else {
                                PropertyInputRow(property: cell.property, value: draft(of: cell),
                                                 computedText: cell.text() ?? "",
                                                 optionActions: isBookLocked ? nil : optionActions(for: cell))
                            }
                        }
                    } footer: {
                        if isLocked {
                            Text("Unlock the leaf to change its properties.")
                        } else if !properties.cells.contains(where: \.isSelection) {
                            EmptyView()
                        } else if isBookLocked {
                            Text("The book is locked: you can choose an option, not change the list.")
                        } else {
                            Text("Hold an option to rename it or change its color.")
                        }
                    }
                    if let date = properties.publishedAt {
                        Section { publishDate(date) }
                    }
                }
            }
            .tint(.primary)
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Properties")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.macGlassButton().tint(.primary)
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
        let shown = Text(verbatim: PropertyDate(stored: stored)?.text(withWeekday: true) ?? stored)
        if isLocked {
            line(PropertyIcon(symbol: "paperplane"), Text("Published")) { shown }
        } else {
            Button { isPickingPublishDate = true } label: {
                line(PropertyIcon(symbol: "paperplane"), Text("Published")) { shown }
                    .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaRowPress)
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

    /// The drafts are written first and forgotten: they name the options as
    /// they were.
    private func optionActions(for cell: LeafProperties.Cell) -> OptionActions {
        func then(_ change: @escaping (LeafViewModel) -> Void) {
            save()
            drafts = [:]
            change(vm)
        }
        return OptionActions(
            add: { name, color in then { $0.addOption(name, color: color, to: cell.id) } },
            update: { option, name, color in then { $0.updateOption(option, name: name, color: color, of: cell.id) } },
            delete: { option in then { $0.deleteOption(option, of: cell.id) } })
    }

    private func save() {
        for (id, value) in drafts { vm.saveProperty(id: id, value: value) }
    }
}
