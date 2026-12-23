import Foundation
import PinkhaFFI

// iCloud conflict versions of a vault file (PHASE-2-VAULT-APP § 4.1–4.4).
// Two devices wrote the same file offline: iCloud keeps the most recent as
// the current version and the others as unresolved conflict versions,
// which keep using the user's quota until they are resolved and removed.

/// One version of a file that iCloud keeps beside the current one.
public protocol ConflictVersion: AnyObject {
    var isResolved: Bool { get set }
    var modificationDate: Date? { get }
    /// « iPhone de Gloire »: guaranteed for a conflict version (its doc).
    var savingComputerName: String? { get }
    /// Replaces the file's contents with this version's.
    func replaceContents(of url: URL) throws
    /// This version's bytes.
    func contents() throws -> Data
}

/// The version store behind the seam, so that the order of the gestures
/// can be tested without iCloud (the simulator makes no conflict).
public protocol ConflictVersionStore {
    func unresolvedVersions(at url: URL) -> [ConflictVersion]
    func removeOtherVersions(at url: URL) throws
    /// Runs `body` inside a coordinated write of `url`: the resolution and
    /// the removal of versions must happen there (doc `removeOtherVersionsOfItem`).
    func coordinateWrite(at url: URL, _ body: (URL) throws -> Void) throws
}

extension NSFileVersion: ConflictVersion {
    public var savingComputerName: String? { localizedNameOfSavingComputer }

    public func replaceContents(of url: URL) throws {
        _ = try replaceItem(at: url, options: [])
    }

    public func contents() throws -> Data {
        // A coordinated read of the version's own file (§ 4.2).
        var coordinationError: NSError?
        var result: Result<Data, Error>?
        NSFileCoordinator(filePresenter: nil).coordinate(
            readingItemAt: url, options: .withoutChanges, error: &coordinationError
        ) { readable in
            result = Result { try Data(contentsOf: readable) }
        }
        if let coordinationError { throw coordinationError }
        guard let result else { throw CocoaError(.fileReadUnknown) }
        return try result.get()
    }
}

/// The system's version store.
public struct SystemConflictVersionStore: ConflictVersionStore {
    let presenter: NSFilePresenter?

    public init(presenter: NSFilePresenter? = nil) {
        self.presenter = presenter
    }

    public func unresolvedVersions(at url: URL) -> [ConflictVersion] {
        NSFileVersion.unresolvedConflictVersionsOfItem(at: url) ?? []
    }

    public func removeOtherVersions(at url: URL) throws {
        try NSFileVersion.removeOtherVersionsOfItem(at: url)
    }

    public func coordinateWrite(at url: URL, _ body: (URL) throws -> Void) throws {
        var coordinationError: NSError?
        var failure: Error?
        NSFileCoordinator(filePresenter: presenter).coordinate(
            writingItemAt: url, options: [], error: &coordinationError
        ) { writable in
            do { try body(writable) } catch { failure = error }
        }
        if let coordinationError { throw coordinationError }
        if let failure { throw failure }
    }
}

/// What the resolution sheet shows of one other version.
public struct ConflictVersionSummary: Identifiable, Equatable, Sendable {
    public let id: Int
    public let modified: Date?
    public let device: String?
    /// The beginning of its text, to recognise it.
    public let preview: String
}

/// The three gestures of § 4.4, in Apple's order: each conflict version is
/// marked resolved, **then** the other versions are removed, inside one
/// coordinated write. The `isResolved` page says « after you resolve the
/// conflict, set this property to true …; you must then remove any
/// versions … that are no longer useful »; a version is never set back to
/// unresolved (that raises an exception).
public struct VaultConflictResolver {
    let store: ConflictVersionStore

    public init(store: ConflictVersionStore = SystemConflictVersionStore()) {
        self.store = store
    }

    public func versions(at url: URL) -> [ConflictVersionSummary] {
        store.unresolvedVersions(at: url).enumerated().map { index, version in
            let text = (try? version.contents()).map { String(decoding: $0.prefix(2_000), as: UTF8.self) } ?? ""
            return ConflictVersionSummary(
                id: index, modified: version.modificationDate, device: version.savingComputerName,
                preview: Self.preview(of: text))
        }
    }

    /// « Keep this version »: the current file stays as it is.
    public func keepCurrent(at url: URL) throws {
        try store.coordinateWrite(at: url) { writable in
            try resolveAll(at: writable)
        }
    }

    /// « Keep the other »: its contents replace the file's.
    public func keepOther(_ index: Int, at url: URL) throws {
        try store.coordinateWrite(at: url) { writable in
            let versions = store.unresolvedVersions(at: writable)
            guard versions.indices.contains(index) else { throw CocoaError(.fileNoSuchFile) }
            try versions[index].replaceContents(of: writable)
            try resolveAll(at: writable)
        }
    }

    /// « Keep both »: every other version is first written as a new leaf by
    /// `copy` (its text, and the device that saved it); then the current
    /// one is kept. A copy that fails stops everything: nothing is resolved
    /// and no version removed.
    public func keepBoth(at url: URL, copy: (String, String?) throws -> Void) throws {
        for version in store.unresolvedVersions(at: url) {
            guard let text = String(data: try version.contents(), encoding: .utf8) else {
                throw CocoaError(.fileReadInapplicableStringEncoding)
            }
            try copy(text, version.savingComputerName)
        }
        try keepCurrent(at: url)
    }

    private func resolveAll(at url: URL) throws {
        for version in store.unresolvedVersions(at: url) where !version.isResolved {
            version.isResolved = true
        }
        try store.removeOtherVersions(at: url)
    }

    /// The first lines of a leaf, without its frontmatter.
    static func preview(of text: String) -> String {
        var lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        if lines.first == "---", let end = lines.dropFirst().firstIndex(of: "---") {
            lines.removeSubrange(0...end)
        }
        let body = lines.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        return body.prefix(4).joined(separator: "\n")
    }
}
