import SwiftUI
import UIKit
import UniformTypeIdentifiers
import PinkhaFFI

// The vault mode's screens (PHASE-2-VAULT-APP § 2.2, § 2.3, § 6.1). Neutral
// by default (`.tint(.primary)`), system colours only: they follow dark mode.

/// The two ways to choose a vault, shared by the settings and the
/// « access lost » screen. Bookmarks and iCloud block: off the main thread.
@MainActor
enum VaultChoice {

    /// Pinkha's own folder: in iCloud when it is there, else on the device.
    static func pinkhaFolder() async throws -> LibraryBackend {
        let record = try await Task.detached(priority: .userInitiated) {
            #if targetEnvironment(macCatalyst)
            guard let shared = VaultRegistry.systemPinkhaRoot(.pinkhaCloud),
                  FileManager.default.fileExists(atPath: shared.path)
            else { throw SharedLibraryMissing() }
            #endif
            return try VaultRegistry.standard().pinkhaVault(iCloudAvailable: VaultRegistry.iCloudAvailable)
        }.value
        return .vault(key: record.key)
    }

    /// A folder from the document picker (`asCopy: false` is what
    /// `.fileImporter` does for a folder: the vault itself, not a copy).
    static func picked(_ url: URL) async throws -> LibraryBackend {
        let record = try await Task.detached(priority: .userInitiated) {
            try VaultRegistry.standard().addPicked(url: url)
        }.value
        return .vault(key: record.key)
    }
}

/// The Mac joins the library in iCloud, it does not start it: a leaf written
/// in an empty one would stop the iPhone from converting its own there.
struct SharedLibraryMissing: LocalizedError {
    var errorDescription: String? {
        String(localized: "There is no Pinkha library in iCloud yet. On your iPhone, open Settings ▸ Advanced ▸ Library in files, and convert your library first.")
    }
}

/// Settings › Advanced › Library in files (beta).
public struct VaultSettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @State private var choosing = false
    @State private var importing = false
    @State private var failure: String?
    @State private var rebuilding = false
    /// The migration of the classic library (PINKHA-CLOUD § 4): built
    /// while the app is on it.
    @State private var migration: VaultMigrationModel?
    /// The folder picker answers the migration, not the toggle.
    @State private var pickingForMigration = false
    @State private var showingMigration = false

    public init() {}

    public var body: some View {
        Form {
            Section {
                Toggle("Library in files", isOn: Binding(
                    get: { settings.libraryBackend != .classic },
                    set: { on in
                        if on { choosing = true } else { settings.libraryBackend = .classic }
                    }))
            } footer: {
                Text("Your current library is not modified. Leaves created here will not appear in it before the migration.")
            }

            if settings.libraryBackend == .classic, let migration {
                VaultMigrationSection(
                    model: migration,
                    onChooseFolder: {
                        pickingForMigration = true
                        importing = true
                    },
                    onShowReport: { showingMigration = true })
            }

            if settings.libraryBackend != .classic {
                Section {
                    LabeledContent("Folder") {
                        Text(verbatim: folderName ?? "—")
                    }
                    statusRow
                    Button("Choose another folder…") { choosing = true }
                    Button {
                        rebuild()
                    } label: {
                        if rebuilding { ProgressView() } else { Text("Rebuild the index") }
                    }
                    .disabled(!isOpen || rebuilding)
                } footer: {
                    Text("Imports and snapshots of the classic library are unavailable in this mode.")
                }
            }
        }
        .tint(.primary)
        .navigationTitle("Library in files")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog("Where should your leaves live?", isPresented: $choosing, titleVisibility: .visible) {
            // Two `LocalizedStringKey`s: a ternary of bare literals would
            // be a `String`, and `Button(String)` skips the string catalog.
            Button(VaultRegistry.iCloudAvailable
                   ? LocalizedStringKey("Pinkha folder (iCloud)")
                   : LocalizedStringKey("Pinkha folder (on this iPhone)")) {
                choose { try await VaultChoice.pinkhaFolder() }
            }
            Button("Choose a folder…") {
                pickingForMigration = false
                importing = true
            }
            Button("Cancel", role: .cancel) {}
        }
        // One importer for both: a second `.fileImporter` on the same view
        // is not presented reliably.
        .fileImporter(isPresented: $importing, allowedContentTypes: [.folder], allowsMultipleSelection: false) { result in
            let forMigration = pickingForMigration
            pickingForMigration = false
            switch result {
            case .success(let urls):
                guard let url = urls.first else { return }
                if forMigration {
                    Task { await migration?.choose(folder: url) }
                } else {
                    choose { try await VaultChoice.picked(url) }
                }
            case .failure(let error):
                failure = error.localizedDescription
            }
        }
        .confirmationDialog(
            "Convert your library to files?",
            isPresented: Binding(get: { migration?.confirming == true },
                                 set: { if !$0 { migration?.confirming = false } }),
            titleVisibility: .visible
        ) {
            Button(migration?.phase == .available(continuing: true)
                   ? LocalizedStringKey("Continue")
                   : LocalizedStringKey("Convert")) {
                runMigration()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Your current library (SQLite) stays as it is: nothing is deleted. Pinkha takes a snapshot of it first, then writes every item into “\(migration?.destination?.displayName ?? "")”. Switching is offered only if every item reads back identical.")
        }
        .sheet(isPresented: $showingMigration) {
            if let migration {
                VaultMigrationSheet(model: migration) { backend in
                    showingMigration = false
                    settings.libraryBackend = backend
                }
            }
        }
        // Rebuilt when the library changes under this screen; never while
        // a migration runs. `.task`, not `onAppear`: a fresh turn of the
        // run loop (the update recursion CLAUDE.md documents).
        .task(id: migrationContext) {
            await prepareMigration()
        }
        .navigationBarBackButtonHidden(migration?.isRunning == true)
        .alert("The folder could not be opened", isPresented: Binding(
            get: { failure != nil }, set: { if !$0 { failure = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: failure ?? "")
        }
    }

    @ViewBuilder
    private var statusRow: some View {
        switch store.vaultStatus {
        case .opening:
            LabeledContent("Status") { ProgressView() }
        case .open:
            LabeledContent("Status") { Text("Ready") }
        case .unreachable:
            LabeledContent("Status") { Text("Unreachable") }
        case .classic:
            EmptyView()
        }
    }

    private var isOpen: Bool {
        if case .open = store.vaultStatus { return true }
        return false
    }

    private var folderName: String? {
        switch store.vaultStatus {
        case .open(let record): record.displayName
        case .unreachable(let record, _): record?.displayName
        case .opening, .classic: nil
        }
    }

    private var migrationContext: String {
        "\(settings.libraryBackend.storageValue)#\(store.connectionID)#\(store.vaultStatus == .classic)"
    }

    private func prepareMigration() async {
        guard settings.libraryBackend == .classic, store.vaultStatus == .classic else {
            if migration?.isRunning != true { migration = nil }
            return
        }
        if let migration, migration.isRunning || migration.report != nil { return }
        let model = VaultMigrationModel(service: Self.migrationService(for: store.api))
        migration = model
        await model.check()
    }

    /// Nil when the open library is not the classic one: nothing to convert.
    private static func migrationService(for api: PinkhaApi?) -> (any VaultMigrationService)? {
        guard let api, !api.isVault() else { return nil }
        #if DEBUG
        // UI tests run on an ephemeral library: they convert it into an
        // ephemeral vault, never into the simulator's Pinkha folder.
        let args = ProcessInfo.processInfo.arguments
        if args.contains("--ui-test-data") || args.contains("--ui-test-clean") {
            let base = FileManager.default.temporaryDirectory
                .appendingPathComponent("pinkha-ui-test-migration-\(UUID().uuidString)", isDirectory: true)
            let registry = VaultRegistry(
                supportDirectory: base.appendingPathComponent("Vaults", isDirectory: true),
                cachesDirectory: base.appendingPathComponent("Caches", isDirectory: true),
                pinkhaRoot: { _ in base.appendingPathComponent("Library", isDirectory: true) })
            return LiveVaultMigration(
                api: api, registry: { registry }, iCloudAvailable: { false },
                fixedFolders: (snapshot: base.appendingPathComponent("Snapshots", isDirectory: true),
                               covers: base.appendingPathComponent("Covers", isDirectory: true),
                               images: base.appendingPathComponent("Images", isDirectory: true)))
        }
        #endif
        return LiveVaultMigration(api: api)
    }

    /// Runs the confirmed migration in its sheet. The screen stays awake,
    /// and iOS is asked for time should the user leave the app meanwhile.
    private func runMigration() {
        guard let migration else { return }
        showingMigration = true
        Haptic.tap()
        Task {
            UIApplication.shared.isIdleTimerDisabled = true
            let background = UIApplication.shared.beginBackgroundTask(withName: "vault-migration")
            await migration.migrate()
            if background != .invalid { UIApplication.shared.endBackgroundTask(background) }
            UIApplication.shared.isIdleTimerDisabled = false
            if migration.switchTarget != nil { Haptic.success() } else { Haptic.warning() }
        }
    }

    private func choose(_ make: @escaping () async throws -> LibraryBackend) {
        Task {
            do {
                settings.libraryBackend = try await make()
            } catch {
                failure = error.localizedDescription
            }
        }
    }

    private func rebuild() {
        guard let api = store.api else { return }
        rebuilding = true
        Task {
            let outcome = await Task.detached(priority: .userInitiated) { () -> String? in
                do {
                    try api.rebuildVaultIndex()
                    return nil
                } catch let error as PinkhaError {
                    return error.userMessage
                } catch {
                    return error.localizedDescription
                }
            }.value
            rebuilding = false
            failure = outcome
            store.load()
        }
    }
}

/// While a vault opens: its first pass reads every file (§ 7.2).
public struct VaultOpeningView: View {
    public init() {}

    public var body: some View {
        VStack(spacing: 16) {
            ProgressView()
            Text("Opening your files…")
                .font(.pinkha(.headline))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground))
    }
}

/// The vault does not open any more (§ 2.3). Never a silent fallback on
/// another vault, never an empty vault in its place: say what happened,
/// offer to pick the folder again or to go back to the classic library.
public struct VaultAccessLostView: View {
    let record: VaultRecord?
    let failure: VaultAccessFailure
    let onChoose: (LibraryBackend) -> Void
    let onRetry: () -> Void
    let onClassic: () -> Void
    @State private var importing = false
    @State private var pickFailure: String?

    public init(record: VaultRecord?, failure: VaultAccessFailure,
                onChoose: @escaping (LibraryBackend) -> Void,
                onRetry: @escaping () -> Void,
                onClassic: @escaping () -> Void) {
        self.record = record
        self.failure = failure
        self.onChoose = onChoose
        self.onRetry = onRetry
        self.onClassic = onClassic
    }

    public var body: some View {
        VStack(spacing: 20) {
            Spacer()
            Image(systemName: "folder.badge.questionmark")
                .font(.system(size: 56, weight: .regular))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text("Pinkha can no longer reach “\(record?.displayName ?? "")”")
                .font(.pinkha(.title2).weight(.semibold))
                .multilineTextAlignment(.center)
            Text(explanation)
                .font(.pinkha(.body))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Text("Nothing was deleted. Your classic library is untouched.")
                .font(.pinkha(.footnote))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Spacer()
            VStack(spacing: 12) {
                if record?.kind == .picked {
                    Button {
                        importing = true
                    } label: {
                        Text("Choose the folder again").frame(maxWidth: .infinity)
                    }
                    .fontWeight(.semibold)
                    .buttonStyle(.bordered)
                } else {
                    Button {
                        onRetry()
                    } label: {
                        Text("Try again").frame(maxWidth: .infinity)
                    }
                    .fontWeight(.semibold)
                    .buttonStyle(.bordered)
                }
                Button {
                    onClassic()
                } label: {
                    Text("Back to the classic library").frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            }
            .controlSize(.large)
        }
        .padding(24)
        .tint(.primary)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground))
        .fileImporter(isPresented: $importing, allowedContentTypes: [.folder], allowsMultipleSelection: false) { result in
            guard case .success(let urls) = result, let url = urls.first else { return }
            Task {
                do {
                    onChoose(try await VaultChoice.picked(url))
                } catch {
                    pickFailure = error.localizedDescription
                }
            }
        }
        .alert("The folder could not be opened", isPresented: Binding(
            get: { pickFailure != nil }, set: { if !$0 { pickFailure = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: pickFailure ?? "")
        }
    }

    private var explanation: LocalizedStringKey {
        switch failure {
        case .unknownVault:
            "This folder is no longer in Pinkha's list."
        case .bookmarkUnresolvable:
            "The folder may have been moved, renamed in another app, or deleted."
        case .accessDenied:
            "Access was withdrawn, perhaps in Settings › Privacy › Files and Folders."
        case .folderMissing:
            "The folder is not where it was."
        case .iCloudUnavailable:
            "iCloud is unavailable. Check that you are signed in and that iCloud Drive is on for Pinkha."
        case .openFailed(let detail):
            "The folder opened, but reading it failed: \(detail)"
        }
    }
}
