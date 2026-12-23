import Foundation
import Observation
import PinkhaFFI

// The vault's safety net in the app (PHASE-2-VAULT-APP § 6.3): its
// snapshots, « restore missing leaves », and an export. Rust does the work
// (`inspect_vault_snapshot`, `restore_vault_missing`, `export_vault`); this
// file only finds the files — an iCloud snapshot not downloaded yet is read
// through `SnapshotCatalog.withLocalFile` — and holds the screen's state.

/// What a vault snapshot holds, as the Backup screen shows it.
public enum VaultSnapshotContents: Equatable, Sendable {
    case reading
    case unreadable
    /// Nothing visible: after a wipe, the newest snapshots are like this,
    /// and the word must stand out — without it they pass for good copies.
    case empty
    case holds(VaultSnapshotCensusFfi)

    init(_ census: VaultSnapshotCensusFfi) {
        let c = census.census
        let visible = c.liveLeaves > 0 || c.liveBooks > 0 || c.liveShelves > 0
        self = visible ? .holds(census) : .empty
    }

    /// Only a snapshot with something visible **and** the bytes of at least
    /// one file can bring anything back. A vault snapshotted while its
    /// files were all still in iCloud lists them without bytes.
    public var isRestorable: Bool {
        if case .holds(let census) = self { return census.files > 0 }
        return false
    }
}

/// What « restore missing leaves » did, and where the vault as it was just
/// before went.
public struct VaultRestoreResult: Equatable, Sendable {
    public let outcome: VaultRestoreOutcomeFfi
    public let safetyCopyInCloud: Bool

    public init(outcome: VaultRestoreOutcomeFfi, safetyCopyInCloud: Bool) {
        self.outcome = outcome
        self.safetyCopyInCloud = safetyCopyInCloud
    }

    /// The safety copy's file name, as Files shows it.
    public var safetyCopyName: String {
        URL(fileURLWithPath: outcome.safetyCopyPath).lastPathComponent
    }
}

public enum VaultBackupError: Error, Equatable {
    /// Neither iCloud nor this device has a folder outside the vault.
    case noFolderOutsideTheVault
}

/// What the vault's Backup screen asks of the outside world: the app's is
/// `LiveVaultBackup`, the tests bring their own. Every call is blocking and
/// runs off the main thread.
public protocol VaultBackupService: Sendable {
    func snapshots() -> [SnapshotEntry]
    func inspect(_ entry: SnapshotEntry) throws -> VaultSnapshotCensusFfi
    func restoreMissing(from entry: SnapshotEntry) throws -> VaultRestoreResult
    /// One snapshot of the vault in a temporary folder of its own, for the
    /// share sheet. The caller removes that folder when it is done.
    func export(now: Date) throws -> URL
    var lastRun: Date? { get }
    var lastRunWentToCloud: Bool { get }
}

/// The vault open in the app, through the real FFI.
public struct LiveVaultBackup: VaultBackupService {
    let api: PinkhaApi
    let key: String
    let root: URL
    /// One folder on this device in place of iCloud and Application
    /// Support: the integration tests' temporary one.
    let fixedFolder: URL?

    public init(api: PinkhaApi, key: String, root: URL) {
        self.init(api: api, key: key, root: root, fixedFolder: nil)
    }

    init(api: PinkhaApi, key: String, root: URL, fixedFolder: URL?) {
        self.api = api
        self.key = key
        self.root = root
        self.fixedFolder = fixedFolder
    }

    private var series: SnapshotSeries { .vault(key: key) }

    public func snapshots() -> [SnapshotEntry] {
        if let fixedFolder {
            return SnapshotCatalog.entries(in: fixedFolder, inCloud: false, prefix: series.filePrefix)
        }
        return SnapshotCatalog.all(of: series)
    }

    private func safetyFolder() -> (url: URL, dansICloud: Bool)? {
        if let fixedFolder { return (fixedFolder, false) }
        return LibrarySnapshots.destination(for: series, outside: root)
    }

    public func inspect(_ entry: SnapshotEntry) throws -> VaultSnapshotCensusFfi {
        try SnapshotCatalog.withLocalFile(entry) { try api.inspectVaultSnapshot(path: $0.path) }
    }

    public func restoreMissing(from entry: SnapshotEntry) throws -> VaultRestoreResult {
        // The safety copy goes where the snapshots go — iCloud first — so
        // that it shows up in the same list, and outlives this device.
        guard let (safety, inCloud) = safetyFolder() else {
            throw VaultBackupError.noFolderOutsideTheVault
        }
        let outcome = try SnapshotCatalog.withLocalFile(entry) {
            try api.restoreVaultMissing(sourcePath: $0.path, safetyDir: safety.path)
        }
        return VaultRestoreResult(outcome: outcome, safetyCopyInCloud: inCloud)
    }

    public func export(now: Date) throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-vault-export-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(Self.exportName(now))
        do {
            _ = try api.exportVault(destPath: file.path)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw error
        }
        return file
    }

    /// Named like an automatic snapshot (`vault-YYYYMMDD-HHMMSS.db`, UTC):
    /// put back in `Snapshots/Vault/<key>/`, the export shows up in this
    /// screen's list and restores like any other.
    static func exportName(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(identifier: "UTC")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return "\(SnapshotSeries.vault(key: "").filePrefix)\(formatter.string(from: date)).db"
    }

    public var lastRun: Date? { LibrarySnapshots.lastRun(of: series) }
    public var lastRunWentToCloud: Bool { LibrarySnapshots.lastRunWentToCloud(of: series) }
}

/// The state of the vault's Backup screen. Every service call leaves the
/// main thread; the state comes back to it.
@MainActor
@Observable
public final class VaultBackupModel {
    public private(set) var entries: [SnapshotEntry] = []
    public private(set) var contents: [URL: VaultSnapshotContents] = [:]
    public private(set) var loading = true
    /// The snapshot the confirmation is about.
    public var pending: SnapshotEntry?
    public private(set) var restoring = false
    public private(set) var lastRestore: VaultRestoreResult?
    public var failure: String?
    public private(set) var exporting = false
    /// The exported file, while the share sheet shows it.
    public var exported: URL?

    @ObservationIgnored let service: any VaultBackupService

    public init(service: any VaultBackupService) {
        self.service = service
    }

    public var lastRun: Date? { service.lastRun }
    public var lastRunWentToCloud: Bool { service.lastRunWentToCloud }

    public func contents(of entry: SnapshotEntry) -> VaultSnapshotContents {
        contents[entry.url] ?? .reading
    }

    /// Lists the snapshots, newest first, then reads them one by one: an
    /// iCloud snapshot may have to download first, and the list fills as
    /// it goes.
    public func load() async {
        let service = service
        let found = await Task.detached(priority: .userInitiated) { service.snapshots() }.value
        entries = Self.newestFirst(found)
        loading = false
        for entry in entries {
            let census = await Task.detached(priority: .userInitiated) { try? service.inspect(entry) }.value
            contents[entry.url] = census.map(VaultSnapshotContents.init) ?? .unreadable
        }
    }

    /// iCloud and this device together, by the date their names carry.
    static func newestFirst(_ entries: [SnapshotEntry]) -> [SnapshotEntry] {
        entries.sorted { a, b in
            switch (a.date, b.date) {
            case let (x?, y?) where x != y: x > y
            case (_?, nil): true
            case (nil, _?): false
            default: a.url.lastPathComponent > b.url.lastPathComponent
            }
        }
    }

    /// Asks to restore from `entry`. An empty or unreadable snapshot stays
    /// in the list — hiding it would say it does not exist — but is not
    /// offered.
    @discardableResult
    public func askToRestore(_ entry: SnapshotEntry) -> Bool {
        guard contents(of: entry).isRestorable else { return false }
        pending = entry
        return true
    }

    /// Restores the missing leaves of the confirmed snapshot. True when it
    /// went through: the caller reloads the library then.
    @discardableResult
    public func restorePending() async -> Bool {
        guard let entry = pending, !restoring else { return false }
        pending = nil
        restoring = true
        let service = service
        let result = await Task.detached(priority: .userInitiated) {
            Result { try service.restoreMissing(from: entry) }
        }.value
        restoring = false
        switch result {
        case .success(let restored):
            lastRestore = restored
            // The safety copy is a snapshot of its own: it joins the list.
            await load()
            return true
        case .failure(let error):
            failure = Self.message(for: error)
            return false
        }
    }

    public func export(now: Date = Date()) async {
        guard !exporting else { return }
        exporting = true
        let service = service
        let result = await Task.detached(priority: .userInitiated) { Result { try service.export(now: now) } }.value
        exporting = false
        switch result {
        case .success(let url): exported = url
        case .failure(let error): failure = Self.message(for: error)
        }
    }

    /// The share sheet closed, shared or not: the temporary folder goes.
    public func exportFinished() {
        if let exported {
            try? FileManager.default.removeItem(at: exported.deletingLastPathComponent())
        }
        exported = nil
    }

    static func message(for error: Error) -> String {
        if let pinkha = error as? PinkhaError { return pinkha.userMessage }
        if error as? VaultBackupError == .noFolderOutsideTheVault {
            return String(localized: "There is no folder outside your vault to keep a copy of it in, so nothing was restored.")
        }
        return error.localizedDescription
    }
}
