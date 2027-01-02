import PinkhaCore
import SwiftUI

/// What the screens around a column can do to its options, for the whole book.
public struct OptionActions {
    public let add: (_ name: String, _ color: String?) -> Void
    public let update: (_ option: String, _ newName: String, _ color: String?) -> Void
    public let delete: (_ option: String) -> Void

    public init(add: @escaping (String, String?) -> Void,
                update: @escaping (String, String, String?) -> Void,
                delete: @escaping (String) -> Void) {
        self.add = add; self.update = update; self.delete = delete
    }
}

/// The option being written: one of the column's, or a new one.
public struct OptionDraft: Identifiable {
    public let option: String?
    let color: OptionColor

    public init(option: String?, color: OptionColor = .none) { self.option = option; self.color = color }
    public var id: String { option ?? "" }
}

/// Renames, colours or deletes one option.
public struct OptionEditorSheet: View {
    private let draft: OptionDraft
    private let taken: Set<String>
    private let actions: OptionActions
    @State private var name: String
    @State private var color: OptionColor
    @State private var asksToDelete = false
    @FocusState private var isNaming: Bool
    @Environment(\.dismiss) private var dismiss

    /// - Parameter others: the column's options; the one edited may be in it.
    public init(_ draft: OptionDraft, others: [String], actions: OptionActions) {
        self.draft = draft
        self.taken = Set(others.filter { $0 != draft.option })
        self.actions = actions
        _name = State(initialValue: draft.option ?? "")
        _color = State(initialValue: draft.color)
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isTaken: Bool { taken.contains(trimmed) }

    public var body: some View {
        NavigationStack {
            PinkhaForm {
                Section {
                    TextField("Name", text: $name)
                        .focused($isNaming)
                        .submitLabel(.done)
                        .onSubmit(save)
                        .accessibilityIdentifier("option-name")
                } footer: {
                    if isTaken { Text("Another option has this name.") }
                }
                Section("Color") {
                    ForEach(OptionColor.allCases) { choice in
                        Button {
                            Haptic.tap()
                            color = choice
                        } label: {
                            HStack {
                                OptionPill(trimmed.isEmpty ? "Aa" : trimmed, color: choice).lineLimit(1)
                                Spacer(minLength: 12)
                                Text(choice.label).foregroundStyle(Color.pinkhaLabelSecondary)
                                Image(systemName: "checkmark").opacity(choice == color ? 1 : 0)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.pinkhaRowPress)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(choice.label)
                        .accessibilityAddTraits(choice == color ? [.isButton, .isSelected] : .isButton)
                        .accessibilityIdentifier("option-color-\(choice.rawValue)")
                    }
                }
                if draft.option != nil {
                    Section {
                        Button("Delete option", role: .destructive) { asksToDelete = true }
                            .tint(.red)
                            .confirmationDialog("Delete this option?", isPresented: $asksToDelete,
                                                titleVisibility: .visible) {
                                Button("Delete", role: .destructive, action: delete)
                            } message: {
                                Text("It is removed from every leaf of the book.")
                            }
                    }
                }
            }
            .navigationTitle(draft.option == nil ? "New option" : "Edit option")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.macGlassButton().tint(.primary)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", action: save).macGlassButton().tint(.primary).disabled(trimmed.isEmpty || isTaken)
                }
            }
        }
        .onAppear { isNaming = draft.option == nil }
        .pinkhaSoftScrollEdges()
    }

    private func save() {
        guard !trimmed.isEmpty, !isTaken else { return }
        if let option = draft.option {
            if trimmed != option || color != draft.color { actions.update(option, trimmed, color.name) }
        } else {
            actions.add(trimmed, color.name)
        }
        dismiss()
    }

    private func delete() {
        if let option = draft.option { actions.delete(option) }
        dismiss()
    }
}
