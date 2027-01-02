import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI

/// Adds a leaf in a leaf. One field does both: what is typed names a new leaf
/// and finds the existing ones.
struct LeafInsertionSheet: View {
    /// The leaf written in: it cannot hold itself.
    let leafId: String
    let api: PinkhaApi
    let onCreate: (String) -> Void
    let onPick: (String) -> Void

    @State private var title = ""
    @State private var found: [LeafMetaFfi] = []
    @State private var errorMessage: String?
    @FocusState private var isTyping: Bool
    @Environment(\.dismiss) private var dismiss

    private var name: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            PinkhaList {
                Section {
                    TextField("Name or search", text: $title)
                        .font(.pinkha(.body))
                        .focused($isTyping)
                        .submitLabel(.done)
                        .onSubmit(create)
                        .accessibilityIdentifier("leaf-insertion-name")
                    Button(action: create) {
                        row(icon: "plus") {
                            if name.isEmpty { Text("New leaf") } else { Text("New leaf “\(name)”") }
                        }
                    }
                    .accessibilityIdentifier("leaf-insertion-create")
                }
                if !found.isEmpty {
                    Section("Existing leaves") {
                        ForEach(found, id: \.id) { leaf in
                            Button { choose(leaf.id) } label: { existing(leaf) }
                                .accessibilityIdentifier("leaf-insertion-existing")
                        }
                    }
                }
            }
            .buttonStyle(.pinkhaRowPress)
            .navigationTitle("Add a leaf")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: { Image(systemName: "xmark") }.tint(.primary).macGlassButton()
                        .accessibilityLabel("Cancel")
                }
            }
        }
        .tint(.primary)
        .pinkhaSoftScrollEdges()
        .task { isTyping = true }
        .task(id: name) { await search() }
        .errorAlert(message: $errorMessage)
    }

    private func row(icon: String, @ViewBuilder title: () -> some View) -> some View {
        Label { title() } icon: { Image(systemName: icon) }
            .font(.pinkha(.body))
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
    }

    @ViewBuilder
    private func existing(_ leaf: LeafMetaFfi) -> some View {
        Label {
            if leaf.titlePlain.isEmpty { Text("Untitled") } else { Text(verbatim: leaf.titlePlain) }
        } icon: {
            if let icon = leaf.icon, !icon.isEmpty, !icon.contains(":") {
                Text(verbatim: icon)
            } else {
                Image(systemName: "doc.text")
            }
        }
        .font(.pinkha(.body))
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
    }

    private func create() {
        onCreate(name)
        dismiss()
    }

    private func choose(_ id: String) {
        onPick(id)
        dismiss()
    }

    private func search() async {
        // One search per pause in the typing, off the main actor.
        if !name.isEmpty { try? await Task.sleep(for: .milliseconds(150)) }
        guard !Task.isCancelled else { return }
        do {
            let leaves = try await Self.leaves(matching: name, api: api)
            guard !Task.isCancelled else { return }
            found = leaves.filter { $0.id != leafId }
        } catch { errorMessage = (error as? PinkhaError)?.userMessage ?? error.localizedDescription }
    }

    @concurrent
    nonisolated private static func leaves(matching name: String, api: PinkhaApi) async throws -> [LeafMetaFfi] {
        name.isEmpty ? try api.listLeaves() : try api.searchLeaves(query: name)
    }
}
