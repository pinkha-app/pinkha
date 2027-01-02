import SwiftUI
import PinkhaFFI

/// Everything about keeping the library safe, in one place: a manual
/// export, the state of the automatic snapshots, and restoring one of them
/// — from inside the app.
///
/// Restoring from inside the app is the point (PRO-146). Until now a lost
/// library was brought back by pushing files into the app's container with
/// `devicectl`, which is the very path suspected of wiping it.
///
/// Reached from the Library's overflow menu, between "Import from…" and
/// "Compost": importing brings content in, backup keeps it, compost lets it
/// go. It used to be a section of Settings, where nobody looks on the day
/// it is needed.
public struct BackupView: View {
    @Environment(PinkhaStore.self) private var store: PinkhaStore?
    @Environment(\.dismiss) private var dismiss

    // Instantanés
    /// Ce que contient chaque instantané, une fois inspecté. Absent = pas
    /// encore lu ; `.failure` = illisible, donc non restaurable.
    @State private var contents: [URL: Result<LibraryCensusFfi, Error>] = [:]
    @State private var entries: [SnapshotEntry] = []
    @State private var loading = true
    @State private var pending: SnapshotEntry?
    @State private var restoring = false
    @State private var outcome: String?
    @State private var failure: String?
    /// Couvertures présentes dans iCloud mais absentes de l'app.
    @State private var missingCovers = 0
    @State private var restoringCovers = false

    // Export
    @State private var exporting = false
    @State private var archive: ReadyArchive?
    @State private var exportError: String?

    /// `URL` n'est pas `Identifiable`, et l'étendre depuis un paquet
    /// partagé imposerait ce choix à tout le projet. Une enveloppe locale
    /// coûte trois lignes et n'engage personne.
    private struct ReadyArchive: Identifiable {
        let id = UUID()
        let url: URL
    }

    public init() {}

    public var body: some View {
        NavigationStack {
            PinkhaList {
                exportSection
                if missingCovers > 0 || restoringCovers { coversSection }
                snapshotsSection
            }
            .navigationTitle("Backup")
            .inlineNavigationTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }.macGlassButton()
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
            .task { await loadSnapshots() }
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
            .alert("Export failed", isPresented: Binding(
                get: { exportError != nil }, set: { if !$0 { exportError = nil } }
            )) {
                Button("OK") { exportError = nil }
            } message: { Text(exportError ?? "") }
            .sheet(item: $archive) { ready in
                ShareSheet(fichiers: [ready.url]) {
                    // L'archive vit dans un dossier temporaire : une fois
                    // partagée (ou annulée), on ne la laisse pas occuper le
                    // disque de l'utilisateur.
                    try? FileManager.default.removeItem(at: ready.url.deletingLastPathComponent())
                    archive = nil
                }
            }
        }
        .tint(.primary)
        .pinkhaSoftScrollEdges()
    }

    // MARK: Export

    private var exportSection: some View {
        Section {
            Button {
                export()
            } label: {
                HStack {
                    Label("Export library", systemImage: "arrow.down.document")
                    Spacer()
                    if exporting { ProgressView() }
                }
            }
            .disabled(exporting || store?.api == nil)

            // Une protection automatique dont l'utilisateur ne voit aucune
            // trace inquiète plus qu'elle ne rassure. Cette ligne est le
            // seul retour qu'il en aura — et le jour où elle affiche une
            // date ancienne, elle devient un avertissement.
            LabeledContent("Last automatic backup") {
                Text(lastBackupText).foregroundStyle(.secondary)
            }
        } footer: {
            Text("Export writes your whole library — leaves, books, shelves, covers and images — to a single file you can keep anywhere. The database inside is standard SQLite, readable without Pinkha.")
        }
    }

    /// Date lisible du dernier instantané automatique, ou une mention
    /// explicite quand il n'y en a pas encore — « jamais » est une
    /// information, un tiret n'en est pas une.
    private var lastBackupText: String {
        guard let date = LibrarySnapshots.lastRun else { return "Never" }
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .full
        let when = f.localizedString(for: date, relativeTo: Date())
        // « Sauvegardé » sur le seul appareil qui peut tomber en panne n'a
        // pas le même sens que « sauvegardé ailleurs ».
        let where_ = LibrarySnapshots.lastRunWentToCloud ? "iCloud" : "this device"
        return "\(when) · \(where_)"
    }

    /// Assemble l'archive hors du fil principal — un `VACUUM INTO` sur une
    /// grosse bibliothèque plus la copie des couvertures se comptent en
    /// secondes, et l'interface doit rester vivante pendant ce temps.
    private func export() {
        guard let api = store?.api, !exporting else { return }
        exporting = true
        Haptic.tap()
        Task {
            do {
                let url = try await Task.detached(priority: .userInitiated) {
                    try LibraryExport.makeArchive(api: api)
                }.value
                exporting = false
                archive = ReadyArchive(url: url)
                Haptic.success()
            } catch {
                exporting = false
                exportError = (error as? PinkhaError)?.userMessage ?? error.localizedDescription
                Haptic.warning()
            }
        }
    }

    // MARK: Couvertures

    /// N'apparaît que s'il y a quelque chose à ramener : après une
    /// restauration faite avant que les couvertures soient sauvegardées,
    /// ou si une copie automatique a échoué.
    private var coversSection: some View {
        Section {
            Button {
                restoreCovers()
            } label: {
                HStack {
                    Label("Restore images", systemImage: "photo.on.rectangle.angled")
                    Spacer()
                    if restoringCovers {
                        ProgressView()
                    } else {
                        Text("\(missingCovers)").foregroundStyle(.secondary)
                    }
                }
            }
            .disabled(restoringCovers)
        } footer: {
            Text("\(missingCovers) images are in iCloud but missing on this device.")
        }
    }

    private func restoreCovers() {
        restoringCovers = true
        Haptic.tap()
        Task {
            let out = await Task.detached(priority: .userInitiated) { CoverBackup.restoreFromCloud() }.value
            missingCovers = await Task.detached(priority: .utility) { CoverBackup.missingLocally() }.value
            restoringCovers = false
            store?.load()
            if let out, out.failed > 0 {
                failure = "\(out.copied) images restored, \(out.failed) could not be read from iCloud. Try again in a moment."
                Haptic.warning()
            } else {
                Haptic.success()
            }
        }
    }

    // MARK: Instantanés

    @ViewBuilder
    private var snapshotsSection: some View {
        Section {
            if loading {
                HStack(spacing: 12) {
                    ProgressView()
                    Text("Looking for snapshots…").foregroundStyle(.secondary)
                }
            } else if entries.isEmpty {
                Text("No snapshots yet. Pinkha takes one automatically when it goes to the background, at most every six hours.")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(entries) { entry in
                    row(entry)
                }
            }
        } header: {
            Text("Restore a snapshot")
        } footer: {
            Text("Restoring also brings back the covers and images saved in iCloud. Your current library is saved as a snapshot before anything is replaced, so a restore can always be undone from this list.")
        }
    }

    @ViewBuilder
    private func row(_ entry: SnapshotEntry) -> some View {
        let state = contents[entry.url]
        Button {
            // Le refus se fait ici, pas par `.disabled` : un bouton désactivé
            // est rendu en gris très pâle, illisible sur fond sombre. La
            // date doit rester lisible même quand la ligne ne se restaure pas.
            guard isRestorable(state) else { return }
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
                            .font(.pinkha(.footnote))
                            .foregroundStyle(.secondary)
                    }
                    contentsLabel(state, entry: entry)
                        .font(.pinkha(.subheadline))
                }
            }
        }
        // Un instantané vide ou illisible reste visible — le cacher ferait
        // croire qu'il n'existe pas — mais ne se restaure pas d'un tap.
        .accessibilityHint(isRestorable(state) ? "Restores this snapshot" : "Cannot be restored")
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

    private func loadSnapshots() async {
        guard let api = store?.api else { loading = false; return }
        let found = await Task.detached(priority: .userInitiated) { SnapshotCatalog.all() }.value
        entries = found
        loading = false
        missingCovers = await Task.detached(priority: .utility) { CoverBackup.missingLocally() }.value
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
                    let out = try SnapshotCatalog.withLocalFile(entry) { file in
                        // La copie de sûreté part au même endroit que les
                        // instantanés : iCloud d'abord, pour qu'un futur
                        // vidage du conteneur ne l'emporte pas.
                        let (safety, _) = LibrarySnapshots.destination()
                        return try api.restoreLibrary(sourcePath: file.path, safetyDir: safety.path)
                    }
                    // Les couvertures ne sont pas dans la base : on ramène
                    // celles qui manquent, sans toucher aux présentes, dans
                    // le même geste — l'utilisateur restaure SA bibliothèque,
                    // pas une base de données.
                    let covers = CoverBackup.restoreFromCloud()
                    return (out, covers)
                }
            }.value
            restoring = false
            switch result {
            case .success(let (out, covers)):
                store.load()
                store.launchVerdict = nil
                missingCovers = await Task.detached(priority: .utility) { CoverBackup.missingLocally() }.value
                let c = out.census
                var text = "Your library now holds \(c.liveLeaves) leaves and \(c.liveBooks) books"
                if let covers, covers.copied > 0 {
                    text += ", and \(covers.copied) cover images came back with them"
                }
                text += ". The previous library was kept as a snapshot."
                // Une image pas encore descendue d'iCloud n'est pas une
                // perte : le bouton « Restore cover images » reste là pour
                // finir le travail. Il faut juste le dire.
                if let covers, covers.failed > 0 {
                    text += " \(covers.failed) cover images are still downloading from iCloud — tap Restore cover images in a moment."
                }
                outcome = text
                Haptic.success()
            case .failure(let error):
                failure = (error as? PinkhaError)?.userMessage ?? error.localizedDescription
                Haptic.warning()
            }
        }
    }
}
