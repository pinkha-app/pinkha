import Foundation
import os

/// One vault the user has opened (PHASE-2-VAULT-APP § 2).
public struct VaultRecord: Codable, Equatable, Hashable, Sendable, Identifiable {
    public enum Kind: String, Codable, Sendable {
        /// `<iCloud container>/Documents/Library/`.
        case pinkhaCloud = "pinkha_cloud"
        /// `<sandbox>/Documents/Library/`, when iCloud was unavailable at
        /// the choice. Never moved to iCloud without the user (§ 2.4).
        case pinkhaLocal = "pinkha_local"
        /// A folder the user picked (Obsidian's vault…), by bookmark.
        case picked
    }

    /// Drawn when the vault is chosen, never derived from its path: the
    /// path changes when the folder is renamed, the bookmark follows (§ 2.5).
    public var key: String
    public var kind: Kind
    public var displayName: String
    /// `.minimalBookmark`, as Apple's « Providing access to directories »
    /// says for iOS. Picked folders only.
    public var bookmark: Data?
    /// A bookmark without options, tried when the minimal one does not
    /// resolve: whether `.minimalBookmark` keeps write access after a
    /// relaunch is unconfirmed (§ 2.3, check D2). The log says which one
    /// opened the vault.
    public var fullBookmark: Data?
    public var created: Date

    public var id: String { key }

    enum CodingKeys: String, CodingKey {
        case key, kind, bookmark, created
        case displayName = "display_name"
        case fullBookmark = "full_bookmark"
    }

    public init(key: String = UUID().uuidString.lowercased(), kind: Kind, displayName: String,
                bookmark: Data? = nil, fullBookmark: Data? = nil, created: Date = Date()) {
        self.key = key
        self.kind = kind
        self.displayName = displayName
        self.bookmark = bookmark
        self.fullBookmark = fullBookmark
        // Whole seconds: what ISO 8601 keeps in `vaults.json`, so that a
        // record read back equals the one written.
        self.created = Date(timeIntervalSince1970: created.timeIntervalSince1970.rounded(.down))
    }
}

/// Why a vault cannot be opened. Never answered by opening another vault,
/// nor by creating an empty one in its place (§ 2.3).
public enum VaultAccessFailure: Error, Equatable, Sendable {
    /// No such key in `vaults.json`.
    case unknownVault
    /// Neither bookmark resolves any more (folder deleted, provider gone).
    case bookmarkUnresolvable(detail: String)
    /// The bookmark resolves, but the system refuses access (revoked in
    /// Settings › Privacy › Files and Folders).
    case accessDenied
    /// The folder is not there, or is not a folder.
    case folderMissing
    /// The vault lives in iCloud, and iCloud is not available now.
    case iCloudUnavailable
    /// Opening the index failed.
    case openFailed(detail: String)
}

/// Bookmark operations behind a seam, so that resolution can be tested
/// without the document picker.
public protocol BookmarkSystem: Sendable {
    func resolve(_ data: Data) throws -> (url: URL, isStale: Bool)
    func bookmark(for url: URL, minimal: Bool) throws -> Data
    func startAccessing(_ url: URL) -> Bool
    func stopAccessing(_ url: URL)
}

/// The real thing. Options as Apple documents them for iOS:
/// `withSecurityScope` is macOS only (its page lists macOS alone).
public struct SystemBookmarks: BookmarkSystem {
    public init() {}

    public func resolve(_ data: Data) throws -> (url: URL, isStale: Bool) {
        var stale = false
        #if targetEnvironment(macCatalyst)
        // A bookmark kept before the sandbox has no scope: it falls through.
        if let url = try? URL(resolvingBookmarkData: data, options: .withSecurityScope,
                              relativeTo: nil, bookmarkDataIsStale: &stale) {
            return (url, stale)
        }
        #endif
        let url = try URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale)
        return (url, stale)
    }

    public func bookmark(for url: URL, minimal: Bool) throws -> Data {
        #if targetEnvironment(macCatalyst)
        // Sandboxed, the Mac app only keeps a chosen folder through a scoped
        // bookmark, and macOS refuses to make one minimal: both kinds are the same.
        if let scoped = try? url.bookmarkData(options: .withSecurityScope,
                                              includingResourceValuesForKeys: nil, relativeTo: nil) {
            return scoped
        }
        #endif
        return try url.bookmarkData(options: minimal ? .minimalBookmark : [],
                                    includingResourceValuesForKeys: nil, relativeTo: nil)
    }

    public func startAccessing(_ url: URL) -> Bool { url.startAccessingSecurityScopedResource() }
    public func stopAccessing(_ url: URL) { url.stopAccessingSecurityScopedResource() }
}

/// Where an opened vault lives, and the access to give back when it closes.
public final class VaultAccess: @unchecked Sendable {
    // `@unchecked`: immutable but for `closed`, guarded by `lock`.
    public let record: VaultRecord
    public let root: URL
    /// Which bookmark opened it: `minimal`, `full`, or nil (Pinkha's own folder).
    public let bookmarkUsed: String?
    private let scoped: Bool
    private let system: BookmarkSystem
    private let lock = NSLock()
    private var closed = false

    init(record: VaultRecord, root: URL, bookmarkUsed: String?, scoped: Bool, system: BookmarkSystem) {
        self.record = record
        self.root = root
        self.bookmarkUsed = bookmarkUsed
        self.scoped = scoped
        self.system = system
    }

    /// Gives the security scope back, once: an access never given back
    /// « leaks kernel resources » (doc `startAccessingSecurityScopedResource()`).
    public func close() {
        let shouldStop = lock.withLock { () -> Bool in
            defer { closed = true }
            return scoped && !closed
        }
        if shouldStop { system.stopAccessing(root) }
    }

    deinit { close() }
}

/// The vaults the user has opened, their bookmarks, and where each keeps
/// its index and caches — all outside the vault (§ 2.3, § 2.5):
///
/// ```
/// Application Support/Pinkha/Vaults/vaults.json     the records
/// Application Support/Pinkha/Vaults/<key>/index.db  one index per vault
/// Caches/Vaults/<key>/                              what can be refetched
/// ```
///
/// Blocking (bookmarks, iCloud): never on the main thread.
public struct VaultRegistry: Sendable {
    public let supportDirectory: URL
    public let cachesDirectory: URL
    let system: BookmarkSystem
    /// The folder Pinkha's own vault lives in, and whether it is in
    /// iCloud; injected by the tests.
    let pinkhaRoot: @Sendable (VaultRecord.Kind) -> URL?

    static let log = Logger(subsystem: "com.gloiiire.pinkha", category: "vault")

    public init(supportDirectory: URL, cachesDirectory: URL,
                system: BookmarkSystem = SystemBookmarks(),
                pinkhaRoot: @escaping @Sendable (VaultRecord.Kind) -> URL? = VaultRegistry.systemPinkhaRoot) {
        self.supportDirectory = supportDirectory
        self.cachesDirectory = cachesDirectory
        self.system = system
        self.pinkhaRoot = pinkhaRoot
    }

    /// The registry of this app: `Application Support/Pinkha/Vaults/` and `Caches/Vaults/`.
    public static func standard() throws -> VaultRegistry {
        let caches = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        return VaultRegistry(
            supportDirectory: try DatabaseLocation.directory().appendingPathComponent("Vaults", isDirectory: true),
            cachesDirectory: caches.appendingPathComponent("Vaults", isDirectory: true))
    }

    // MARK: Records

    private var recordsFile: URL { supportDirectory.appendingPathComponent("vaults.json") }

    public func records() -> [VaultRecord] {
        guard let data = try? Data(contentsOf: recordsFile) else { return [] }
        return (try? Self.decoder.decode([VaultRecord].self, from: data)) ?? []
    }

    public func record(key: String) -> VaultRecord? {
        records().first { $0.key == key }
    }

    func save(_ records: [VaultRecord]) throws {
        try FileManager.default.createDirectory(at: supportDirectory, withIntermediateDirectories: true)
        try Self.encoder.encode(records).write(to: recordsFile, options: .atomic)
    }

    private func upsert(_ record: VaultRecord) throws {
        var all = records().filter { $0.key != record.key }
        all.append(record)
        try save(all)
    }

    /// Pinkha's own vault: in iCloud when it is available, else in the
    /// sandbox. The choice is made once and kept; an existing record of the
    /// same kind is reused, so its index is too.
    public func pinkhaVault(iCloudAvailable: Bool) throws -> VaultRecord {
        let kind: VaultRecord.Kind = iCloudAvailable ? .pinkhaCloud : .pinkhaLocal
        if let existing = records().first(where: { $0.kind == kind }) { return existing }
        // Named in the user's language when chosen, as Files names it.
        let name = kind == .pinkhaCloud
            ? String(localized: "iCloud Drive ▸ Pinkha ▸ Library")
            : String(localized: "On My iPhone ▸ Pinkha ▸ Library")
        let record = VaultRecord(kind: kind, displayName: name)
        try upsert(record)
        return record
    }

    /// A folder from the document picker, whose URL is security-scoped.
    /// Picking the same folder again gives a new key, and a new index (§ 2.5).
    public func addPicked(url: URL) throws -> VaultRecord {
        let accessing = system.startAccessing(url)
        defer { if accessing { system.stopAccessing(url) } }
        let minimal = try system.bookmark(for: url, minimal: true)
        let full = try? system.bookmark(for: url, minimal: false)
        let record = VaultRecord(kind: .picked, displayName: Self.displayName(of: url),
                                 bookmark: minimal, fullBookmark: full)
        try upsert(record)
        return record
    }

    /// `Parent ▸ Folder`, what the « access lost » screen names.
    static func displayName(of url: URL) -> String {
        let name = url.lastPathComponent
        let parent = url.deletingLastPathComponent().lastPathComponent
        return parent.isEmpty || parent == "/" ? name : "\(parent) ▸ \(name)"
    }

    // MARK: Locations outside the vault

    public func indexPath(for key: String) throws -> String {
        let dir = supportDirectory.appendingPathComponent(key, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("index.db").path
    }

    public func cacheDirectory(for key: String) throws -> String {
        let dir = cachesDirectory.appendingPathComponent(key, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.path
    }

    // MARK: Opening

    /// Finds the vault's folder and opens its access. A stale bookmark is
    /// replaced by a fresh one made from the resolved URL, as the
    /// initializer's documentation says. Every failure is a failure: the
    /// caller shows « access lost », never another vault.
    public func open(key: String) -> Result<VaultAccess, VaultAccessFailure> {
        guard let record = record(key: key) else { return .failure(.unknownVault) }
        switch record.kind {
        case .pinkhaCloud, .pinkhaLocal:
            guard let root = pinkhaRoot(record.kind) else { return .failure(.iCloudUnavailable) }
            do {
                // Pinkha's own folder: creating it is opening it.
                try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            } catch {
                return .failure(.openFailed(detail: error.localizedDescription))
            }
            return .success(VaultAccess(record: record, root: root, bookmarkUsed: nil, scoped: false, system: system))
        case .picked:
            return openPicked(record)
        }
    }

    private func openPicked(_ record: VaultRecord) -> Result<VaultAccess, VaultAccessFailure> {
        let candidates: [(String, Data)] = [("minimal", record.bookmark), ("full", record.fullBookmark)]
            .compactMap { name, data in data.map { (name, $0) } }
        var lastError = "no bookmark"
        for (name, data) in candidates {
            let resolved: (url: URL, isStale: Bool)
            do {
                resolved = try system.resolve(data)
            } catch {
                lastError = error.localizedDescription
                Self.log.error("vault \(record.key, privacy: .public): the \(name, privacy: .public) bookmark does not resolve: \(error.localizedDescription, privacy: .public)")
                continue
            }
            guard system.startAccessing(resolved.url) else {
                Self.log.error("vault \(record.key, privacy: .public): access refused through the \(name, privacy: .public) bookmark")
                return .failure(.accessDenied)
            }
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: resolved.url.path, isDirectory: &isDirectory),
                  isDirectory.boolValue
            else {
                system.stopAccessing(resolved.url)
                return .failure(.folderMissing)
            }
            if resolved.isStale {
                refreshBookmarks(of: record, from: resolved.url)
            }
            Self.log.notice("vault \(record.key, privacy: .public) opened through the \(name, privacy: .public) bookmark (stale: \(resolved.isStale, privacy: .public))")
            return .success(VaultAccess(record: record, root: resolved.url, bookmarkUsed: name, scoped: true, system: system))
        }
        return .failure(.bookmarkUnresolvable(detail: lastError))
    }

    /// Called while the access is open, which making a bookmark needs.
    private func refreshBookmarks(of record: VaultRecord, from url: URL) {
        var updated = record
        if let minimal = try? system.bookmark(for: url, minimal: true) { updated.bookmark = minimal }
        if let full = try? system.bookmark(for: url, minimal: false) { updated.fullBookmark = full }
        do {
            try upsert(updated)
        } catch {
            Self.log.error("vault \(record.key, privacy: .public): could not keep the refreshed bookmark: \(error.localizedDescription, privacy: .public)")
        }
    }

    // MARK: Pinkha's own folder

    /// `<iCloud container>/Documents/Library/`, or the sandbox's
    /// `Documents/Library/` (visible in Files through `UIFileSharingEnabled`:
    /// in a vault the files are the interface, § 2.4). Calls
    /// `url(forUbiquityContainerIdentifier:)`, which must not run on the
    /// main thread (its documentation).
    public static func systemPinkhaRoot(_ kind: VaultRecord.Kind) -> URL? {
        let fileManager = FileManager.default
        switch kind {
        case .pinkhaCloud:
            guard fileManager.ubiquityIdentityToken != nil,
                  let container = ICloudContainer.sharedURL(fileManager)
            else { return nil }
            return container.appendingPathComponent("Documents/Library", isDirectory: true)
        case .pinkhaLocal:
            guard let documents = try? fileManager.url(
                for: .documentDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            else { return nil }
            return documents.appendingPathComponent("Library", isDirectory: true)
        case .picked:
            return nil
        }
    }

    /// `ubiquityIdentityToken` is « relatively fast » (its documentation):
    /// the way to know whether iCloud is there before choosing.
    public static var iCloudAvailable: Bool {
        FileManager.default.ubiquityIdentityToken != nil
    }

    static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return encoder
    }()

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()
}
