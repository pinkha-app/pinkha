import Foundation
import Observation
import PinkhaFFI

// The migration of the classic library into a vault, for the app
// (PINKHA-CLOUD § 4). Rust does the work (`migration_destination_state`,
// `migrate_library_to_vault`): it snapshots the classic library, writes
// every item from that snapshot, copies the pictures, then reads the vault
// back through a fresh index and compares it item by item. The classic
// library is never written. This file only finds the folders and holds the
// screen's state.

/// Why the migration is not offered.
public enum VaultMigrationUnavailable: Equatable, Sendable {
    /// The app is not on the classic library (or it did not open).
    case noClassicLibrary
    /// The destination holds files that are not a migration's.
    case notEmpty
    /// A migration already finished there.
    case alreadyMigrated
    /// The destination could not be reached or read.
    case unreachable(String)
}

/// One step of a running migration, as the screen shows it.
public struct VaultMigrationProgress: Equatable, Sendable {
    public let step: MigrationStepFfi?
    public let done: UInt32
    public let total: UInt32

    public init(step: MigrationStepFfi?, done: UInt32, total: UInt32) {
        self.step = step
        self.done = done
        self.total = total
    }

    public static let starting = VaultMigrationProgress(step: nil, done: 0, total: 0)

    /// Between 0 and 1; `nil` while the step has no total to count against.
    public var fraction: Double? {
        guard total > 0 else { return nil }
        return min(1, Double(done) / Double(total))
    }
}

public enum VaultMigrationPhase: Equatable, Sendable {
    case checking
    case unavailable(VaultMigrationUnavailable)
    /// `continuing`: an earlier run stopped half-way; running again
    /// continues it.
    case available(continuing: Bool)
    case running(VaultMigrationProgress)
    case finished(MigrationReportFfi)
    case failed(String)
}

public enum VaultMigrationError: Error, Equatable {
    /// iCloud was chosen and is gone, or the sandbox has no Documents.
    case destinationUnavailable
    /// Neither iCloud nor this device has a folder outside the vault for
    /// the classic library's snapshot.
    case noFolderOutsideTheVault
}

/// What the migration screen asks of the outside world: the app's is
/// `LiveVaultMigration`, the tests bring their own. Every call is blocking
/// and runs off the main thread.
public protocol VaultMigrationService: Sendable {
    /// Pinkha's own vault folder: in iCloud when it is there.
    func defaultDestination() throws -> VaultRecord
    /// A folder from the document picker (an Obsidian vault may be one).
    func pickedDestination(_ url: URL) throws -> VaultRecord
    func state(of destination: VaultRecord) throws -> MigrationDestinationFfi
    /// `progress` is called on the thread that migrates, never the main one.
    func migrate(to destination: VaultRecord,
                 progress: @escaping @Sendable (VaultMigrationProgress) -> Void) throws -> MigrationReportFfi
}

/// Relays Rust's progress calls to a closure. Called on the migrating
/// thread; never calls back into `PinkhaApi`.
final class MigrationProgressRelay: MigrationProgressListener {
    let relay: @Sendable (VaultMigrationProgress) -> Void

    init(_ relay: @escaping @Sendable (VaultMigrationProgress) -> Void) {
        self.relay = relay
    }

    func onProgress(step: MigrationStepFfi, done: UInt32, total: UInt32) {
        relay(VaultMigrationProgress(step: step, done: done, total: total))
    }
}

/// The classic library open in the app, through the real FFI, into a vault
/// of the app's registry — with the same index and cache paths
/// `VaultOpener` opens that vault with afterwards.
public struct LiveVaultMigration: VaultMigrationService {
    let api: PinkhaApi
    let registry: @Sendable () throws -> VaultRegistry
    let iCloudAvailable: @Sendable () -> Bool
    /// Folders in place of the app's, for the integration tests: where the
    /// snapshot goes, and where covers and images are.
    let fixedFolders: (snapshot: URL, covers: URL, images: URL)?

    public init(api: PinkhaApi) {
        self.init(api: api, registry: { try VaultRegistry.standard() },
                  iCloudAvailable: { VaultRegistry.iCloudAvailable }, fixedFolders: nil)
    }

    init(api: PinkhaApi,
         registry: @escaping @Sendable () throws -> VaultRegistry,
         iCloudAvailable: @escaping @Sendable () -> Bool,
         fixedFolders: (snapshot: URL, covers: URL, images: URL)?) {
        self.api = api
        self.registry = registry
        self.iCloudAvailable = iCloudAvailable
        self.fixedFolders = fixedFolders
    }

    public func defaultDestination() throws -> VaultRecord {
        try registry().pinkhaVault(iCloudAvailable: iCloudAvailable())
    }

    public func pickedDestination(_ url: URL) throws -> VaultRecord {
        try registry().addPicked(url: url)
    }

    public func state(of destination: VaultRecord) throws -> MigrationDestinationFfi {
        let registry = try registry()
        // Pinkha's own folder that does not exist yet is empty: asking
        // would create it (in iCloud) just for looking at the settings.
        if destination.kind != .picked {
            guard let root = registry.pinkhaRoot(destination.kind) else {
                throw VaultMigrationError.destinationUnavailable
            }
            guard FileManager.default.fileExists(atPath: root.path) else { return .empty }
        }
        let access = try open(destination, in: registry)
        defer { access.close() }
        return try api.migrationDestinationState(destFiles: CoordinatedVaultFiles(root: access.root))
    }

    public func migrate(to destination: VaultRecord,
                        progress: @escaping @Sendable (VaultMigrationProgress) -> Void) throws -> MigrationReportFfi {
        let registry = try registry()
        let access = try open(destination, in: registry)
        defer { access.close() }
        let sources = try sources(outside: access.root)
        return try api.migrateLibraryToVault(
            destFiles: CoordinatedVaultFiles(root: access.root),
            indexPath: try registry.indexPath(for: destination.key),
            cacheDir: try registry.cacheDirectory(for: destination.key),
            sources: sources,
            progress: MigrationProgressRelay(progress))
    }

    private func open(_ destination: VaultRecord, in registry: VaultRegistry) throws -> VaultAccess {
        switch registry.open(key: destination.key) {
        case .success(let access): return access
        case .failure(let failure): throw failure
        }
    }

    /// The classic snapshot goes where the classic snapshots go — iCloud
    /// first — as long as that is outside the vault.
    private func sources(outside root: URL) throws -> MigrationSourcesFfi {
        if let fixedFolders {
            return MigrationSourcesFfi(snapshotDir: fixedFolders.snapshot.path,
                                       coversDir: fixedFolders.covers.path,
                                       imagesDir: fixedFolders.images.path)
        }
        guard let (snapshot, _) = LibrarySnapshots.destination(for: .classic, outside: root) else {
            throw VaultMigrationError.noFolderOutsideTheVault
        }
        return MigrationSourcesFfi(snapshotDir: snapshot.path,
                                   coversDir: try CoverImageStorage.directory().path,
                                   imagesDir: try ImageStorage.directory().path)
    }
}

/// The state of the migration section and its progress sheet. Every
/// service call leaves the main thread; the state comes back to it.
@MainActor
@Observable
public final class VaultMigrationModel {
    public private(set) var phase: VaultMigrationPhase = .checking
    public private(set) var destination: VaultRecord?
    /// Set when the user asked to migrate: the confirmation shows.
    public var confirming = false

    @ObservationIgnored let service: (any VaultMigrationService)?

    /// `service` is nil when the app is not on the classic library: there
    /// is nothing to migrate from.
    public init(service: (any VaultMigrationService)?) {
        self.service = service
    }

    public var isRunning: Bool {
        if case .running = phase { return true }
        return false
    }

    public var canMigrate: Bool {
        if case .available = phase { return true }
        return false
    }

    /// The finished report, whatever it says.
    public var report: MigrationReportFfi? {
        if case .finished(let report) = phase { return report }
        return nil
    }

    /// The library to switch to — only when every item read back identical.
    public var switchTarget: LibraryBackend? {
        guard let report, report.clean, let destination else { return nil }
        return .vault(key: destination.key)
    }

    /// Finds Pinkha's own vault folder and what it holds.
    public func check() async {
        guard let service else {
            phase = .unavailable(.noClassicLibrary)
            return
        }
        guard !isRunning else { return }
        phase = .checking
        let result = await Task.detached(priority: .userInitiated) {
            Result { () throws -> (VaultRecord, MigrationDestinationFfi) in
                let record = try service.defaultDestination()
                return (record, try service.state(of: record))
            }
        }.value
        apply(result)
    }

    /// Another folder: one the user picked (an Obsidian vault holding only
    /// `.obsidian/` is allowed).
    public func choose(folder url: URL) async {
        guard let service, !isRunning else { return }
        phase = .checking
        let result = await Task.detached(priority: .userInitiated) {
            Result { () throws -> (VaultRecord, MigrationDestinationFfi) in
                let record = try service.pickedDestination(url)
                return (record, try service.state(of: record))
            }
        }.value
        apply(result)
    }

    private func apply(_ result: Result<(VaultRecord, MigrationDestinationFfi), Error>) {
        switch result {
        case .success(let (record, state)):
            destination = record
            phase = Self.phase(for: state)
        case .failure(let error):
            phase = .unavailable(.unreachable(Self.message(for: error)))
        }
    }

    static func phase(for state: MigrationDestinationFfi) -> VaultMigrationPhase {
        switch state {
        case .empty, .obsidianOnly: .available(continuing: false)
        case .interrupted: .available(continuing: true)
        case .migrated: .unavailable(.alreadyMigrated)
        case .notEmpty: .unavailable(.notEmpty)
        }
    }

    /// Asks to migrate: the confirmation shows, if the destination allows it.
    @discardableResult
    public func askToMigrate() -> Bool {
        guard canMigrate else { return false }
        confirming = true
        return true
    }

    /// Runs the confirmed migration. Progress comes back on the main queue,
    /// in the order Rust sent it.
    public func migrate() async {
        guard let service, let destination, canMigrate else { return }
        confirming = false
        phase = .running(.starting)
        // Held until the end: a progress call that outlives the run is
        // dropped by `show`, not lost to a freed model.
        let model = self
        let result = await Task.detached(priority: .userInitiated) {
            Result {
                try service.migrate(to: destination) { progress in
                    DispatchQueue.main.async {
                        MainActor.assumeIsolated { model.show(progress) }
                    }
                }
            }
        }.value
        switch result {
        case .success(let report): phase = .finished(report)
        case .failure(let error): phase = .failed(Self.message(for: error))
        }
    }

    /// A progress call that arrives after the end is dropped.
    func show(_ progress: VaultMigrationProgress) {
        guard isRunning else { return }
        phase = .running(progress)
    }

    static func message(for error: Error) -> String {
        if let pinkha = error as? PinkhaError { return pinkha.userMessage }
        switch error as? VaultMigrationError {
        case .destinationUnavailable:
            return String(localized: "Pinkha's folder is unavailable. If it is in iCloud, check that you are signed in and that iCloud Drive is on for Pinkha.")
        case .noFolderOutsideTheVault:
            return String(localized: "There is no folder outside the destination to keep a snapshot of your library in, so nothing was converted.")
        case nil:
            break
        }
        if let failure = error as? VaultAccessFailure {
            switch failure {
            case .iCloudUnavailable:
                return String(localized: "iCloud is unavailable. Check that you are signed in and that iCloud Drive is on for Pinkha.")
            case .accessDenied:
                return String(localized: "Access to the folder was refused.")
            case .folderMissing, .bookmarkUnresolvable, .unknownVault:
                return String(localized: "The folder is not where it was.")
            case .openFailed(let detail):
                return detail
            }
        }
        return error.localizedDescription
    }
}
