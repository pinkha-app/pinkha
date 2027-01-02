import SwiftUI
import PinkhaFFI

/// Backup for a vault (PHASE-2-VAULT-APP § 6.3): the « … » menu's Backup
/// entry shows this one in vault mode, where the classic view's snapshots
/// and restore cannot reach the vault.
///
/// It never replaces a file. « Restore missing leaves » writes back only
/// what the vault lost, and saves the vault as it is first; for anything
/// else, the snapshots are in Files (`Snapshots/Vault/<key>/`), and the
/// export is one file the user keeps anywhere.
///
/// Presented with an explicit `.environment(store)`, like `BackupView`: an
/// iOS 26 sheet does not reliably inherit the presenter's environment.
public struct VaultBackupView: View {
    @Environment(PinkhaStore.self) private var store: PinkhaStore?
    @Environment(\.dismiss) private var dismiss

    @State private var model: VaultBackupModel?
    /// Set when the view is given its model (previews, tests); otherwise
    /// built from the store's open vault.
    private let givenModel: VaultBackupModel?

    public init() { givenModel = nil }

    public init(model: VaultBackupModel) { givenModel = model }

    public var body: some View {
        NavigationStack {
            Group {
                if let model {
                    VaultBackupList(model: model)
                } else {
                    ContentUnavailableView("No vault is open", systemImage: "folder.badge.questionmark")
                        .pinkhaPaper()
                }
            }
            .navigationTitle("Backup")
            .inlineNavigationTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }.tint(.primary).macGlassButton()
                }
            }
        }
        .tint(.primary)
        // `.task`, not `onAppear`: it runs on a fresh turn of the run loop
        // (the update recursion CLAUDE.md documents for sheets).
        .task {
            if model == nil { model = givenModel ?? makeModel() }
            await model?.load()
            #if DEBUG
            await driveForChecks()
            #endif
        }
        .pinkhaSoftScrollEdges()
    }

    #if DEBUG
    /// Checks on the simulator without tapping (XCUITest is out of order,
    /// CLAUDE.md): `--ui-test-vault-restore` asks to restore the newest
    /// restorable snapshot (the confirmation shows), and
    /// `--ui-test-vault-restore-confirm` confirms it (the outcome shows).
    private func driveForChecks() async {
        let args = ProcessInfo.processInfo.arguments
        guard let model, args.contains("--ui-test-vault-restore") else { return }
        guard let entry = model.entries.first(where: { model.contents(of: $0).isRestorable }) else { return }
        model.askToRestore(entry)
        if args.contains("--ui-test-vault-restore-confirm") {
            try? await Task.sleep(for: .seconds(1))
            await model.restorePending()
            store?.load()
        }
    }
    #endif

    private func makeModel() -> VaultBackupModel? {
        guard let store, let api = store.api, let vault = store.openVault else { return nil }
        return VaultBackupModel(service: LiveVaultBackup(api: api, key: vault.key, root: vault.root))
    }
}

private struct VaultBackupList: View {
    @Bindable var model: VaultBackupModel
    @Environment(PinkhaStore.self) private var store: PinkhaStore?

    var body: some View {
        PinkhaList {
            exportSection
            if let restore = model.lastRestore { outcomeSection(restore) }
            snapshotsSection
        }
        .tint(.primary)
        .disabled(model.restoring)
        .overlay {
            if model.restoring {
                ProgressView("Restoring…")
                    .padding(24)
                    .background(.regularMaterial, in: .rect(cornerRadius: 16))
            }
        }
        .confirmationDialog(
            "Restore missing leaves?",
            isPresented: Binding(get: { model.pending != nil }, set: { if !$0 { model.pending = nil } }),
            titleVisibility: .visible,
            presenting: model.pending
        ) { _ in
            Button("Restore missing leaves") { restore() }
            Button("Cancel", role: .cancel) { model.pending = nil }
        } message: { entry in
            Text("Pinkha writes back from the snapshot of \(dateText(entry)) only what is missing from your vault. It never replaces a file that is there. Your vault as it is now is saved as a snapshot first.")
        }
        .alert("Something went wrong", isPresented: Binding(
            get: { model.failure != nil }, set: { if !$0 { model.failure = nil } }
        )) {
            Button("OK") { model.failure = nil }
        } message: { Text(model.failure ?? "") }
        .sheet(isPresented: Binding(
            get: { model.exported != nil }, set: { if !$0 { model.exportFinished() } }
        )) {
            if let file = model.exported {
                ShareSheet(fichiers: [file]) { model.exportFinished() }
            }
        }
    }

    private func restore() {
        Haptic.tap()
        Task {
            if await model.restorePending() {
                store?.load()
                // The alert of a vanished library has been answered.
                store?.launchVerdict = nil
                Haptic.success()
            } else {
                Haptic.warning()
            }
        }
    }

    // MARK: Export

    private var exportSection: some View {
        Section {
            Button {
                Haptic.tap()
                Task { await model.export() }
            } label: {
                HStack {
                    Label("Export vault", systemImage: "arrow.down.document")
                    Spacer()
                    if model.exporting { ProgressView() }
                }
            }
            .disabled(model.exporting)

            LabeledContent("Last automatic snapshot") {
                lastSnapshotText.foregroundStyle(.secondary)
            }
        } footer: {
            Text("Export writes the text of every leaf, book and shelf in your vault to a single file you can keep anywhere. Images in _assets are not in it: they stay in your vault folder.")
        }
    }

    /// « Never » is information; a dash is not. And « saved » on the one
    /// device that can break does not mean « saved elsewhere ».
    private var lastSnapshotText: Text {
        guard let date = model.lastRun else { return Text("Never") }
        let when = date.formatted(.relative(presentation: .named, unitsStyle: .wide))
        return model.lastRunWentToCloud
            ? Text("\(when) · iCloud")
            : Text("\(when) · this device")
    }

    // MARK: Outcome

    private func outcomeSection(_ restore: VaultRestoreResult) -> some View {
        let o = restore.outcome
        return Section {
            LabeledContent("Restored", value: "\(o.restored.count)")
            LabeledContent("Already in your vault", value: "\(o.alreadyPresent)")
            if !o.pathTaken.isEmpty {
                LabeledContent("Place taken by another file", value: "\(o.pathTaken.count)")
            }
            if o.damaged > 0 {
                LabeledContent("Damaged copies, not written", value: "\(o.damaged)")
            }
            if o.withoutBytes > 0 {
                LabeledContent("Not in the snapshot (still in iCloud then)", value: "\(o.withoutBytes)")
            }
            if !o.restored.isEmpty {
                DisclosureGroup("Restored files") {
                    ForEach(o.restored, id: \.self) { path in
                        Text(path).font(.pinkha(.footnote).monospaced()).foregroundStyle(.secondary)
                    }
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("Your vault before the restore")
                Text(restore.safetyCopyName)
                    .font(.pinkha(.footnote).monospaced())
                    .foregroundStyle(.secondary)
                Text(restore.safetyCopyInCloud
                     ? "iCloud Drive ▸ Pinkha ▸ Snapshots ▸ Vault"
                     : "On this device, in Pinkha's snapshots")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            }
            .accessibilityElement(children: .combine)
        } header: {
            Text("Last restore")
        } footer: {
            Text("Nothing was replaced. To undo, send the restored leaves to the Compost: the list above names them.")
        }
    }

    // MARK: Snapshots

    @ViewBuilder
    private var snapshotsSection: some View {
        Section {
            if model.loading {
                HStack(spacing: 12) {
                    ProgressView()
                    Text("Looking for snapshots…").foregroundStyle(.secondary)
                }
            } else if model.entries.isEmpty {
                Text("No snapshots yet. Pinkha takes one automatically when it goes to the background, at most every six hours.")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(model.entries) { entry in
                    row(entry)
                }
            }
        } header: {
            Text("Restore missing leaves")
        } footer: {
            Text("Choose a snapshot to bring back the leaves, books and shelves your vault has lost since. A file that is in your vault is never replaced.")
        }
    }

    @ViewBuilder
    private func row(_ entry: SnapshotEntry) -> some View {
        let contents = model.contents(of: entry)
        Button {
            // Refused here, not with `.disabled`: a disabled button is drawn
            // in a very pale grey, unreadable on a dark background. The date
            // must stay readable even when the row cannot restore.
            model.askToRestore(entry)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Image(systemName: entry.inCloud ? "icloud" : "iphone")
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(entry.inCloud ? Text("In iCloud") : Text("On this device"))
                VStack(alignment: .leading, spacing: 4) {
                    Text(dateText(entry))
                    if entry.isSafetyCopy {
                        Text("Saved before a restore")
                            .font(.pinkha(.footnote))
                            .foregroundStyle(.secondary)
                    }
                    contentsLabel(contents)
                        .font(.pinkha(.subheadline))
                }
            }
        }
        .accessibilityHint(contents.isRestorable ? Text("Restores the missing leaves") : Text("Cannot be restored"))
    }

    @ViewBuilder
    private func contentsLabel(_ contents: VaultSnapshotContents) -> some View {
        switch contents {
        case .reading:
            Text("Reading…").foregroundStyle(.secondary)
        case .unreadable:
            Label("Unreadable", systemImage: "exclamationmark.triangle")
                .foregroundStyle(.secondary)
        case .empty:
            Label("Empty", systemImage: "tray")
                .foregroundStyle(.secondary)
        case .holds(let census) where census.files == 0:
            Label("Only names: its files were still in iCloud", systemImage: "icloud.slash")
                .foregroundStyle(.secondary)
        case .holds(let census):
            // One plural key per count (`Localizable.xcstrings`), joined.
            let leaves = Text("\(Int(census.census.liveLeaves)) leaves")
            let books = Text("\(Int(census.census.liveBooks)) books")
            let shelves = Text("\(Int(census.census.liveShelves)) shelves")
            Text("\(leaves) · \(books) · \(shelves)")
        }
    }

    private func dateText(_ entry: SnapshotEntry) -> String {
        guard let date = entry.date else { return entry.url.lastPathComponent }
        return date.formatted(date: .abbreviated, time: .shortened)
    }
}
