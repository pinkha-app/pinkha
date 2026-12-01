import SwiftUI
import PinkhaFFI

/// Lists every snapshot with what it holds, and restores one into the live
/// library — from inside the app.
///
/// Restoring from inside the app is the point (PRO-146). Until now a lost
/// library was brought back by pushing files into the app's container with
/// `devicectl`, which is the very path suspected of wiping it.
public struct SnapshotRestoreView: View {
    @Environment(PinkhaStore.self) private var store: PinkhaStore?
    @Environment(\.dismiss) private var dismiss

    /// Ce que contient chaque instantané, une fois inspecté. Absent = pas
    /// encore lu ; `.failure` = illisible, donc non restaurable.
    @State private var contents: [URL: Result<LibraryCensusFfi, Error>] = [:]
    @State private var entries: [SnapshotEntry] = []
    @State private var loading = true
    @State private var pending: SnapshotEntry?
    @State private var restoring = false
    @State private var outcome: String?
    @State private var failure: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            List {
                if loading {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text("Looking for snapshots…").foregroundStyle(.secondary)
                    }
                } else if entries.isEmpty {
                    ContentUnavailableView(
                        "No snapshots yet",
                        systemImage: "clock.arrow.circlepath",
                        description: Text("Pinkha takes one automatically when it goes to the background, at most every six hours.")
                    )
                } else {
                    Section {
                        ForEach(entries) { entry in
                            row(entry)
                        }
                    } footer: {
                        Text("Your current library is saved as a snapshot before anything is replaced, so a restore can always be undone from this list.")
                    }
                }
            }
            .navigationTitle("Restore")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
            .disabled(restoring)
            .overlay {
                if restoring {
                    ProgressView("Restoring…")
                        .padding(24)
                        .background(.regularMaterial, in: .rect(cornerRadius: 16))
                }
            }
            .task { await load() }
            .confirmationDialog(
                "Replace your library?",
                isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } }),
                titleVisibility: .visible,
                presenting: pending
            ) { entry in
                Button("Restore this snapshot", role: .destructive) { restore(entry) }
                Button("Cancel", role: .cancel) { pending = nil }
            } message: { entry in
                Text("The snapshot from \(dateText(entry)) holds \(summary(for: entry)). Your current library will be saved as a snapshot first.")
            }
            .alert("Library restored", isPresented: Binding(
                get: { outcome != nil }, set: { if !$0 { outcome = nil } }
            )) {
                Button("OK") { outcome = nil; dismiss() }
            } message: { Text(outcome ?? "") }
            .alert("Restore failed", isPresented: Binding(
                get: { failure != nil }, set: { if !$0 { failure = nil } }
            )) {
                Button("OK") { failure = nil }
            } message: { Text(failure ?? "") }
        }
        .tint(.primary)
    }

    // MARK: Rangée

    @ViewBuilder
    private func row(_ entry: SnapshotEntry) -> some View {
        let state = contents[entry.url]
        Button {
            pending = entry
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Image(systemName: entry.inCloud ? "icloud" : "iphone")
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(entry.inCloud ? "In iCloud" : "On this device")
                VStack(alignment: .leading, spacing: 4) {
                    Text(dateText(entry))
                    if entry.isSafetyCopy {
                        Text("Saved before a restore")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                    contentsLabel(state, entry: entry)
                        .font(.subheadline)
                }
            }
        }
        // Un instantané vide ou illisible reste visible — le cacher ferait
        // croire qu'il n'existe pas — mais ne se restaure pas d'un tap.
        .disabled(!isRestorable(state))
    }

    @ViewBuilder
    private func contentsLabel(_ state: Result<LibraryCensusFfi, Error>?, entry: SnapshotEntry) -> some View {
        switch state {
        case .none:
            Text("Reading…").foregroundStyle(.secondary)
        case .failure:
            Label("Unreadable", systemImage: "exclamationmark.triangle")
                .foregroundStyle(.secondary)
        case .success(let c) where c.liveLeaves == 0 && c.liveBooks == 0 && c.liveShelves == 0:
            // « Vide » doit sauter aux yeux : c'est exactement l'instantané
            // qui, sans ce mot, passerait pour une bonne copie récente.
            Label("Empty", systemImage: "tray")
                .foregroundStyle(.secondary)
        case .success:
            Text(summary(for: entry))
        }
    }

    private func isRestorable(_ state: Result<LibraryCensusFfi, Error>?) -> Bool {
        if case .success(let c) = state {
            return c.liveLeaves > 0 || c.liveBooks > 0 || c.liveShelves > 0
        }
        return false
    }

    private func summary(for entry: SnapshotEntry) -> String {
        guard case .success(let c) = contents[entry.url] else { return "an unknown content" }
        let leaves = c.liveLeaves == 1 ? "1 leaf" : "\(c.liveLeaves) leaves"
        let books = c.liveBooks == 1 ? "1 book" : "\(c.liveBooks) books"
        return "\(leaves) · \(books)"
    }

    private func dateText(_ entry: SnapshotEntry) -> String {
        guard let date = entry.date else { return entry.url.lastPathComponent }
        return date.formatted(date: .abbreviated, time: .shortened)
    }

    // MARK: Chargement et restauration — hors du fil principal

    private func load() async {
        guard let api = store?.api else { loading = false; return }
        let found = await Task.detached(priority: .userInitiated) { SnapshotCatalog.all() }.value
        entries = found
        loading = false
        // Inspecter un par un : chaque instantané iCloud peut demander un
        // téléchargement, et la liste doit se remplir au fur et à mesure.
        for entry in found {
            let result = await Task.detached(priority: .userInitiated) {
                Result { try SnapshotCatalog.withLocalFile(entry) { try api.inspectSnapshot(path: $0.path) } }
            }.value
            contents[entry.url] = result
        }
    }

    private func restore(_ entry: SnapshotEntry) {
        guard let store, let api = store.api else { return }
        pending = nil
        restoring = true
        Haptic.tap()
        Task {
            let result = await Task.detached(priority: .userInitiated) {
                Result {
                    try SnapshotCatalog.withLocalFile(entry) { file in
                        // La copie de sûreté part au même endroit que les
                        // instantanés : iCloud d'abord, pour qu'un futur
                        // vidage du conteneur ne l'emporte pas.
                        let (safety, _) = LibrarySnapshots.destination()
                        return try api.restoreLibrary(sourcePath: file.path, safetyDir: safety.path)
                    }
                }
            }.value
            restoring = false
            switch result {
            case .success(let out):
                store.load()
                store.launchVerdict = nil
                let c = out.census
                outcome = "Your library now holds \(c.liveLeaves) leaves and \(c.liveBooks) books. The previous one was kept as a snapshot."
                Haptic.success()
            case .failure(let error):
                failure = (error as? PinkhaError)?.userMessage ?? error.localizedDescription
                Haptic.warning()
            }
        }
    }
}
