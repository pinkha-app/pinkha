import Darwin
import Foundation
import os
import PinkhaFFI

// What iCloud says of a file in an iCloud vault, and what it costs to ask
// (PHASE-2-VAULT-APP § 3.7, § 7.3).
//
// `isUbiquitousItem`, `ubiquitousItemDownloadingStatus` and
// `ubiquitousItemHasUnresolvedConflicts` are each answered by the iCloud
// daemon, one file at a time: neither `enumerator(at:includingPropertiesForKeys:)`
// nor `contentsOfDirectory(at:includingPropertiesForKeys:)` fetches them in
// bulk. A walk of 2,526 entries of iCloud Drive took 2.6–8.9 s with them and
// 14–16 ms without (Mac, 2026-12-16). So a walk asks them only where the
// answer may have changed:
//
//   placeholder `.X.icloud`      a ghost by its name, nothing asked
//   dataless file (`SF_DATALESS`) a ghost candidate: asked
//   same date and size as when    the remembered answer, nothing asked
//   last asked
//   anything else                 asked, and remembered
//
// What a walk cannot see — a conflict version arriving while the file keeps
// its date — comes from the presenter's `didGain`/`didResolve` (a `stat`,
// which always asks), from opening the leaf (the same `stat`), and from a
// sweep after a return to the app (`sweepConflicts`).

/// The two answers of iCloud the store needs: where the bytes are, and
/// whether versions wait for a choice.
public struct ICloudStatus: Equatable, Sendable {
    public var download: VaultDownload
    public var hasConflicts: Bool

    public init(download: VaultDownload, hasConflicts: Bool) {
        self.download = download
        self.hasConflicts = hasConflicts
    }
}

/// Where the answers come from: the system, or a test standing in for an
/// iCloud the simulator does not have.
public protocol ICloudStatusSource: Sendable {
    /// One round trip to the iCloud daemon.
    func status(at url: URL) throws -> ICloudStatus
    /// Local and cheap: whether the file system marks the file dataless,
    /// its bytes elsewhere. `lstat(2)`, no daemon involved.
    func isDataless(at url: URL) -> Bool
}

public struct SystemICloudStatusSource: ICloudStatusSource {
    public init() {}

    public func status(at url: URL) throws -> ICloudStatus {
        // A fresh URL: a URL keeps what it fetched in its cache, and off the
        // main thread nothing empties that cache (doc `resourceValues(forKeys:)`,
        // header `NSURL.h`). The sweep must hear iCloud, not an old answer.
        let fresh = URL(fileURLWithPath: url.path)
        let values = try fresh.resourceValues(forKeys: [
            .isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey,
            .ubiquitousItemHasUnresolvedConflictsKey,
        ])
        return ICloudStatus(
            download: VaultDownloadState.of(
                isUbiquitous: values.isUbiquitousItem, status: values.ubiquitousItemDownloadingStatus),
            hasConflicts: values.ubiquitousItemHasUnresolvedConflicts == true)
    }

    public func isDataless(at url: URL) -> Bool {
        var info = Darwin.stat()
        guard lstat(url.path, &info) == 0 else { return false }
        return info.st_flags & UInt32(SF_DATALESS) != 0
    }
}

/// What iCloud last said of each file, and the date and size it said it
/// for. Thread-safe: the store's thread walks, the sweep runs beside it.
public final class ICloudStatusLedger: @unchecked Sendable {
    // `@unchecked`: `entries` is guarded by `lock`.

    public struct Entry: Equatable, Sendable {
        public var modifiedMs: Int64?
        public var size: UInt64?
        public var status: ICloudStatus
    }

    /// What a walk does for one file.
    public enum Plan: Equatable, Sendable {
        /// Ask iCloud, then remember.
        case ask
        /// Nothing to ask: this is what iCloud said, and the file has not
        /// changed since.
        case reuse(ICloudStatus)
    }

    private let lock = NSLock()
    private var entries: [String: Entry] = [:]

    public init() {}

    /// Whether an answer can be reused. Never for a dataless file — its
    /// bytes may have gone since —, never for one that was a ghost — they
    /// may have come —, and never without a date to compare.
    public static func plan(isDataless: Bool, remembered: Entry?, modifiedMs: Int64?, size: UInt64?) -> Plan {
        guard !isDataless,
              let remembered,
              remembered.status.download != .notDownloaded,
              let modifiedMs,
              remembered.modifiedMs == modifiedMs,
              remembered.size == size
        else { return .ask }
        return .reuse(remembered.status)
    }

    public func plan(path: String, isDataless: Bool, modifiedMs: Int64?, size: UInt64?) -> Plan {
        let remembered = lock.withLock { entries[path] }
        return Self.plan(isDataless: isDataless, remembered: remembered, modifiedMs: modifiedMs, size: size)
    }

    public func record(path: String, modifiedMs: Int64?, size: UInt64?, status: ICloudStatus) {
        lock.withLock { entries[path] = Entry(modifiedMs: modifiedMs, size: size, status: status) }
    }

    public func entry(path: String) -> Entry? {
        lock.withLock { entries[path] }
    }

    /// Updates only the answer, keeping the date and size it was for.
    /// `false` when the path is unknown or the answer did not change.
    @discardableResult
    public func update(path: String, status: ICloudStatus) -> Bool {
        lock.withLock {
            guard var entry = entries[path], entry.status != status else { return false }
            entry.status = status
            entries[path] = entry
            return true
        }
    }

    /// Forgets the paths under `dir` (all of them for `""`) that the walk
    /// did not meet: they are gone.
    public func keepOnly(_ seen: Set<String>, under dir: String) {
        lock.withLock {
            entries = entries.filter { path, _ in
                seen.contains(path) || !(dir.isEmpty || path.hasPrefix(dir + "/"))
            }
        }
    }

    public var paths: [String] {
        lock.withLock { entries.keys.sorted() }
    }

    public var isEmpty: Bool {
        lock.withLock { entries.isEmpty }
    }
}

/// When the conflict sweep is due: after a return to the app, at most once
/// per `interval` (the walk at opening asked every file already).
public struct ConflictSweepSchedule: Sendable {
    public let interval: TimeInterval

    public init(interval: TimeInterval = 10 * 60) {
        self.interval = interval
    }

    public func isDue(lastSweep: Date?, now: Date) -> Bool {
        guard let lastSweep else { return true }
        return now.timeIntervalSince(lastSweep) >= interval
    }
}

/// What one walk of an iCloud vault asked, for the log and the tests.
public struct ICloudWalkReport: Equatable, Sendable {
    /// Files and folders met.
    public var entries = 0
    /// Round trips to the iCloud daemon.
    public var asked = 0
    /// Files the file system marks dataless.
    public var dataless = 0
    /// Files iCloud calls not downloaded.
    public var notDownloaded = 0
    /// Asked files on which the cheap filter and iCloud disagree: dataless
    /// but downloaded, or not downloaded without being dataless. The second
    /// kind is a ghost the filter would miss once the answer is remembered.
    public var disagreements = 0
    /// Legacy `.X.icloud` placeholders met: ghosts by their name.
    public var placeholders = 0

    public init() {}

    static let log = Logger(subsystem: "com.gloiiire.pinkha", category: "vault")

    /// One line per full walk: what step D6 reads on the iPhone (§ 8.3).
    func publish(elapsed: Duration) {
        let ms = elapsed.components.seconds * 1000 + elapsed.components.attoseconds / 1_000_000_000_000_000
        Self.log.notice("iCloud walk: \(entries, privacy: .public) entries, \(asked, privacy: .public) asked, \(dataless, privacy: .public) dataless, \(notDownloaded, privacy: .public) not downloaded, \(placeholders, privacy: .public) placeholders, \(disagreements, privacy: .public) disagreements, \(ms, privacy: .public) ms")
    }
}

/// Whoever can sweep an iCloud vault's conflicts: `CoordinatedVaultFiles`,
/// or a test.
public protocol ICloudConflictSweeping: AnyObject, Sendable {
    func sweepConflicts(isCancelled: () -> Bool) -> [String]
}

/// A value behind a lock.
public final class LockedValue<Value: Sendable>: @unchecked Sendable {
    // `@unchecked`: `value` is only touched under `lock`.
    private let lock = NSLock()
    private var value: Value

    public init(_ value: Value) {
        self.value = value
    }

    public func get() -> Value {
        lock.withLock { value }
    }

    public func set(_ newValue: Value) {
        lock.withLock { value = newValue }
    }

    public func update(_ change: (inout Value) -> Void) {
        lock.withLock { change(&value) }
    }
}
