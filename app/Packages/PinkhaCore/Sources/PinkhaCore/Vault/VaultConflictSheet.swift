import SwiftUI
import PinkhaFFI

/// Choosing between iCloud's versions of a leaf (PHASE-2-VAULT-APP § 4.2,
/// § 4.4): keep this one, keep another, or keep both. Closing the sheet
/// without a choice keeps both — nothing is ever lost (§ 9, risk 8).
public struct VaultConflictSheet: View {
    let leafId: String
    let onResolved: () -> Void
    @Environment(PinkhaStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var versions: [ConflictVersionSummary]?
    @State private var working = false
    @State private var chose = false
    @State private var failure: String?

    public init(leafId: String, onResolved: @escaping () -> Void) {
        self.leafId = leafId
        self.onResolved = onResolved
    }

    public var body: some View {
        NavigationStack {
            List {
                Section {
                    Button { resolve(.keepCurrent) } label: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Keep this version").font(.pinkha(.body).weight(.semibold))
                            Text("The one Pinkha shows now.").font(.pinkha(.caption)).foregroundStyle(.secondary)
                        }
                    }
                } footer: {
                    Text("The other versions are removed from iCloud.")
                }

                Section {
                    if let versions {
                        ForEach(versions) { version in
                            Button { resolve(.keepOther(version.id)) } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(version.device ?? String(localized: "Another device"))
                                        .font(.pinkha(.body).weight(.semibold))
                                    if let modified = version.modified {
                                        Text(modified.formatted(date: .abbreviated, time: .shortened))
                                            .font(.pinkha(.caption)).foregroundStyle(.secondary)
                                    }
                                    if !version.preview.isEmpty {
                                        Text(verbatim: version.preview)
                                            .font(.pinkha(.footnote)).foregroundStyle(.secondary).lineLimit(4)
                                    }
                                }
                            }
                        }
                    } else {
                        ProgressView()
                    }
                } header: {
                    Text("Other versions")
                } footer: {
                    Text("Keeping another version replaces this one with it.")
                }

                Section {
                    Button { resolve(.keepBoth) } label: {
                        Text("Keep both").font(.pinkha(.body).weight(.semibold))
                    }
                } footer: {
                    Text("Each other version becomes a new leaf beside this one.")
                }
            }
            .tint(.primary)
            .disabled(working)
            .navigationTitle("Versions of this leaf")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    if working { ProgressView() }
                }
            }
            .alert("The versions could not be resolved", isPresented: Binding(
                get: { failure != nil }, set: { if !$0 { failure = nil } })
            ) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: failure ?? "")
            }
        }
        .task { await loadVersions() }
        .onDisappear {
            if !chose { resolve(.keepBoth, closing: true) }
        }
        .pinkhaSoftScrollEdges()
    }

    private enum Choice: Sendable {
        case keepCurrent
        case keepOther(Int)
        case keepBoth
    }

    private func loadVersions() async {
        guard let file = store.vaultFile(ofLeaf: leafId) else { versions = []; return }
        let url = file.url
        versions = await Task.detached(priority: .userInitiated) {
            VaultConflictResolver().versions(at: url)
        }.value
    }

    private func resolve(_ choice: Choice, closing: Bool = false) {
        guard !chose, let api = store.api, let file = store.vaultFile(ofLeaf: leafId) else { return }
        chose = true
        working = true
        let leafId = leafId
        let presenter = store.vaultPresenter
        let suffixFor: @Sendable (String?) -> String = { device in
            String(localized: "conflict, \(device ?? String(localized: "another device"))")
        }
        Task {
            let outcome = await Task.detached(priority: .userInitiated) { () -> String? in
                let resolver = VaultConflictResolver(store: SystemConflictVersionStore(presenter: presenter))
                do {
                    switch choice {
                    case .keepCurrent:
                        try resolver.keepCurrent(at: file.url)
                    case .keepOther(let index):
                        try resolver.keepOther(index, at: file.url)
                    case .keepBoth:
                        try resolver.keepBoth(at: file.url) { text, device in
                            _ = try api.keepVersionCopy(id: leafId, text: text, suffix: suffixFor(device))
                        }
                    }
                    return nil
                } catch let error as PinkhaError {
                    return error.userMessage
                } catch {
                    return error.localizedDescription
                }
            }.value
            working = false
            // The file changed under the index: read it again, then the
            // editor reloads from the resolved source (§ 4.4).
            store.refreshVault(.paths([file.path]))
            store.load()
            onResolved()
            if let outcome {
                chose = false
                if !closing { failure = outcome }
            } else if !closing {
                dismiss()
            }
        }
    }
}
