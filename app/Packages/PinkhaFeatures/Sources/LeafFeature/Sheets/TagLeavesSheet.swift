import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI

/// See `LeafView.openedTag`.
struct OpenedTag: Identifiable {
    let name: String
    var id: String { name }
}

/// The leaves that have a tag, or one nested in it.
struct TagLeavesSheet: View {
    let tag: String
    let api: PinkhaApi
    let onOpen: (String) -> Void
    @State private var leaves: [LeafMetaFfi] = []
    @State private var errorMessage: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            PinkhaList {
                ForEach(leaves, id: \.id) { leaf in
                    Button { onOpen(leaf.id) } label: {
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
                    .buttonStyle(.pinkhaRowPress)
                }
            }
            .tint(.primary)
            .navigationTitle(Text(verbatim: "#\(tag)"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() }.tint(.primary).macGlassButton() }
            }
        }
        .tint(.primary)
        .presentationDetents([.medium, .large])
        .task { tryCatch(into: &errorMessage) { leaves = try api.leavesWithTag(name: tag) } }
        .errorAlert(message: $errorMessage)
    }
}
