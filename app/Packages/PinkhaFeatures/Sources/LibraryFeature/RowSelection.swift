import SwiftUI

// ── Selecting several rows ────────────────────────────────────────────────────
//
// One selection mode for every list of the library: the home and the shelves
// show the same buttons, the same words and the same confirmation.

/// The rows picked while a list is in selection mode.
struct RowSelection {
    var editMode: EditMode = .inactive
    var ids: Set<String> = []

    var isActive: Bool { editMode == .active }

    mutating func toggleMode() {
        if isActive { leave() } else { editMode = .active }
    }

    mutating func leave() {
        editMode = .inactive
        ids.removeAll()
    }
}

extension Binding where Value == RowSelection {
    /// For `List(selection:)`. Out of selection mode it stays empty: iOS 26
    /// otherwise leaves the row just opened highlighted after going back.
    var rows: Binding<Set<String>> {
        Binding<Set<String>>(
            get: { wrappedValue.isActive ? wrappedValue.ids : [] },
            set: { if wrappedValue.isActive { wrappedValue.ids = $0 } }
        )
    }
}

/// « Select », then « Done ».
struct SelectionModeButton: View {
    @Binding var selection: RowSelection
    /// A bar with four buttons has no room for the word at large text sizes.
    var showsIconOnly = false

    var body: some View {
        Button {
            withAnimation(.easeInOut(duration: 0.2)) { selection.toggleMode() }
        } label: {
            if showsIconOnly {
                Label(
                    selection.isActive ? "Done" : "Select",
                    systemImage: selection.isActive ? "checkmark.circle.fill" : "checkmark.circle")
            } else {
                Text(selection.isActive ? "Done" : "Select")
            }
        }
        .macGlassButton()
        // The Mac's bar squeezes the word to « S… » otherwise.
        .fixedSize()
        .tint(.primary)
        .accessibilityIdentifier("selection-mode")
    }
}

/// « Delete (3) ». At the top of the screen: the bottom bar belongs to the
/// tabs and the search bubble.
struct DeleteSelectionButton: View {
    let selection: RowSelection
    let action: () -> Void

    var body: some View {
        Button(role: .destructive, action: action) {
            if selection.ids.isEmpty {
                Label("Delete", systemImage: "trash")
            } else {
                Label("Delete (\(selection.ids.count))", systemImage: "trash")
            }
        }
        .tint(.red)
        .disabled(selection.ids.isEmpty)
        .accessibilityIdentifier("delete-selection")
    }
}

extension View {
    /// Must sit on the `List`, never inside a `Section`.
    func deleteSelectionDialog(isPresented: Binding<Bool>, count: Int,
                               delete: @escaping () -> Void) -> some View {
        confirmationDialog("Delete \(count) items?", isPresented: isPresented,
                           titleVisibility: .visible) {
            Button("Delete", role: .destructive, action: delete)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("They'll move to the trash.")
        }
    }
}
