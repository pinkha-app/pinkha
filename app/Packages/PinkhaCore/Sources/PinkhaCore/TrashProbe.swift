#if DEBUG
import CryptoKit
import Foundation
import Network
import os

/// The trash probe's logic (PHASE-2-VAULT-APP.md § 5.3, step S5): build each
/// case T1–T8 out of throwaway files, call `trashItem` on it, and record what
/// happened. Every call blocks on disk or on iCloud, so callers run it off the
/// main thread.
///
/// Safety rules, each one load-bearing:
/// - the probe only ever creates items whose name starts with `namePrefix`,
///   and `trash` refuses any other name (`isProbeOwned`);
/// - it never writes into the Library, `Documents/Library/`, or a vault's
///   existing files — only into its own `pinkha-trash-probe-<stamp>/` folders,
///   or as one new file at the top of a folder the human picked for it;
/// - it never deletes anything: leftover folders are listed in the report for
///   the human to remove from Files (VAULT-FORMAT § 20.6, PRO-146).
public enum TrashProbe {
    public static let namePrefix = "pinkha-trash-probe-"

    static let log = Logger(subsystem: "com.gloiiire.pinkha", category: "trash-probe")

    /// How long T6 waits for its file to reach iCloud before it can be evicted.
    static let uploadTimeout: TimeInterval = 90
    /// How long T6 waits for the eviction to show on disk.
    static let evictionTimeout: TimeInterval = 15

    // MARK: Ownership

    /// True when the probe named this item. An iCloud placeholder of a probe
    /// file (`.pinkha-trash-probe-….md.icloud`) counts as the probe's too.
    public static func isProbeOwned(_ url: URL) -> Bool {
        var name = url.lastPathComponent
        if name.hasPrefix(".") { name.removeFirst() }
        return name.hasPrefix(namePrefix)
    }

    static func itemName(_ id: TrashProbeCaseID, stamp: String) -> String {
        "\(namePrefix)\(id.rawValue)-\(stamp)"
    }

    // MARK: Places

    /// `<iCloud container>/Documents/pinkha-trash-probe-<stamp>/`. A subfolder
    /// of `Documents/`, like the vault's `Documents/Library/` (§ 2.1), without
    /// creating `Library/` itself, which the vault will own. Nil without
    /// iCloud. Never call from the main thread (the API's own rule).
    public static func containerFolder(stamp: String) -> URL? {
        FileManager.default.url(forUbiquityContainerIdentifier: nil)?
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("\(namePrefix)\(stamp)", isDirectory: true)
    }

    /// `<sandbox>/Documents/pinkha-trash-probe-<stamp>/`: the local fallback,
    /// visible in Files › On My iPhone › Pinkha.
    public static func localFolder(stamp: String) -> URL? {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?
            .appendingPathComponent("\(namePrefix)\(stamp)", isDirectory: true)
    }

    // MARK: Running a case

    /// Runs a container or local case: resolves its place, creates the probe
    /// folder, then runs. Returns the folder so the report can list it.
    public static func runAutomatic(_ id: TrashProbeCaseID, stamp: String,
                                    now: Date = Date()) -> (TrashProbeCaseResult, URL?) {
        let network = networkStatus()
        let folder: URL?
        switch id.location {
        case .pinkhaContainer: folder = containerFolder(stamp: stamp)
        case .localFallback: folder = localFolder(stamp: stamp)
        case .pickedFolder: folder = nil
        }
        guard let folder else {
            let reason = id.location == .pickedFolder
                ? "This case needs a folder picked by hand."
                : "The iCloud container is unavailable (signed out of iCloud, or iCloud Drive off for Pinkha)."
            return (TrashProbeCaseResult(caseId: id, ranAt: now, network: network,
                                         status: .skipped, skipReason: reason), nil)
        }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        } catch {
            return (TrashProbeCaseResult(caseId: id, ranAt: now, network: network, status: .skipped,
                                         skipReason: "Could not create the probe folder: \(TrashProbeError(error).message)"),
                    nil)
        }
        return (run(id, in: folder, stamp: stamp, network: network, now: now), folder)
    }

    /// Runs T3 or T4 in a folder chosen in the system picker. Goes through a
    /// `.minimalBookmark` round trip, as the real vault will (§ 2.3), so the
    /// URL that gets trashed is the one a relaunch would hold.
    public static func runPicked(_ id: TrashProbeCaseID, pickedFolder: URL, stamp: String,
                                 now: Date = Date()) -> TrashProbeCaseResult {
        let network = networkStatus()
        var notes: [String] = []
        let pickedAccess = pickedFolder.startAccessingSecurityScopedResource()
        defer { if pickedAccess { pickedFolder.stopAccessingSecurityScopedResource() } }
        notes.append("Picked folder: \(pickedFolder.path); startAccessingSecurityScopedResource = \(pickedAccess).")

        var folder = pickedFolder
        do {
            let bookmark = try pickedFolder.bookmarkData(options: .minimalBookmark,
                                                         includingResourceValuesForKeys: nil,
                                                         relativeTo: nil)
            var stale = false
            folder = try URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &stale)
            notes.append("Bookmark: \(bookmark.count) bytes, stale = \(stale), resolves to the picked path = \(folder.standardizedFileURL.path == pickedFolder.standardizedFileURL.path).")
        } catch {
            notes.append("Bookmark round trip failed, using the picked URL: \(TrashProbeError(error).message).")
        }
        let resolvedAccess = folder.startAccessingSecurityScopedResource()
        defer { if resolvedAccess { folder.stopAccessingSecurityScopedResource() } }
        notes.append("Resolved URL startAccessingSecurityScopedResource = \(resolvedAccess).")

        var result = run(id, in: folder, stamp: stamp, network: network, now: now)
        result.notes.insert(contentsOf: notes, at: 0)
        return result
    }

    /// Builds the case's item inside `folder` and trashes it. `folder` must
    /// exist and be accessible. This is what the integration test drives.
    public static func run(_ id: TrashProbeCaseID, in folder: URL, stamp: String,
                           network: String, now: Date = Date()) -> TrashProbeCaseResult {
        var notes: [String] = []
        let item: URL
        do {
            switch id {
            case .t2:
                item = try makeFolderItem(id, in: folder, stamp: stamp)
            case .t7:
                // The purge path for real: a file sitting in the vault's
                // `.trash/`, next to which iOS keeps its own `.Trash` name.
                let dotTrash = folder.appendingPathComponent(".trash", isDirectory: true)
                try FileManager.default.createDirectory(at: dotTrash, withIntermediateDirectories: true)
                item = try makeFileItem(id, in: dotTrash, stamp: stamp)
                notes.append("Volume case-sensitive = \(describe(caseSensitive(folder))); on a case-insensitive volume .trash and .Trash are the same name.")
            case .t6:
                let file = try makeFileItem(id, in: folder, stamp: stamp)
                guard let phantom = makePhantom(file, notes: &notes) else {
                    return TrashProbeCaseResult(caseId: id, ranAt: now, network: network, status: .skipped,
                                                skipReason: "Could not turn the file into a phantom; it stays in the probe folder.",
                                                before: state(of: file), notes: notes)
                }
                item = phantom
            default:
                item = try makeFileItem(id, in: folder, stamp: stamp)
            }
        } catch {
            return TrashProbeCaseResult(caseId: id, ranAt: now, network: network, status: .skipped,
                                        skipReason: "Could not create the test item: \(TrashProbeError(error).message)",
                                        error: TrashProbeError(error), notes: notes)
        }
        if id == .t8 && network == "satisfied" {
            notes.append("The network was reachable: this T8 run does not test Airplane Mode.")
        }

        let before = state(of: item)
        let outcome = trash(item, coordinated: id.isCoordinated)
        let resulting = outcome.resultingURL
        let result = TrashProbeCaseResult(
            caseId: id, ranAt: now, network: network,
            status: outcome.error == nil ? .trashed : .failed,
            before: before,
            error: outcome.error.map(TrashProbeError.init),
            resultingPath: resulting?.path,
            sourceExistsAfter: FileManager.default.fileExists(atPath: item.path),
            result: resulting.map { state(of: $0) },
            durationMs: outcome.milliseconds,
            notes: notes)
        logResult(result)
        return result
    }

    // MARK: The call under test

    public struct TrashOutcome {
        public var resultingURL: URL?
        public var error: (any Error)?
        public var milliseconds: Double
    }

    /// `trashItem`, inside a `.forDeleting` coordination (§ 5.2) or bare.
    /// Refuses, without touching the disk, any item the probe did not name.
    public static func trash(_ url: URL, coordinated: Bool) -> TrashOutcome {
        guard isProbeOwned(url) else {
            let refusal = NSError(domain: "TrashProbe", code: 1, userInfo: [
                NSLocalizedDescriptionKey: "Refused: \(url.lastPathComponent) was not created by the trash probe."
            ])
            return TrashOutcome(resultingURL: nil, error: refusal, milliseconds: 0)
        }
        let start = ContinuousClock.now
        var resulting: URL?
        var failure: (any Error)?
        let callTrash: (URL) -> Void = { target in
            var out: NSURL?
            do {
                try FileManager.default.trashItem(at: target, resultingItemURL: &out)
                resulting = out as URL?
            } catch {
                failure = error
            }
        }
        if coordinated {
            var coordinationError: NSError?
            NSFileCoordinator(filePresenter: nil)
                .coordinate(writingItemAt: url, options: .forDeleting, error: &coordinationError, byAccessor: callTrash)
            if let coordinationError { failure = coordinationError }
        } else {
            callTrash(url)
        }
        let elapsed = ContinuousClock.now - start
        let ms = Double(elapsed.components.seconds) * 1_000
            + Double(elapsed.components.attoseconds) / 1e15
        return TrashOutcome(resultingURL: resulting, error: failure, milliseconds: ms)
    }

    // MARK: Building items

    static func makeFileItem(_ id: TrashProbeCaseID, in folder: URL, stamp: String) throws -> URL {
        let url = folder.appendingPathComponent("\(itemName(id, stamp: stamp)).md")
        try writeCoordinated(probeContent(id, stamp: stamp), to: url)
        return url
    }

    static func makeFolderItem(_ id: TrashProbeCaseID, in folder: URL, stamp: String) throws -> URL {
        let item = folder.appendingPathComponent(itemName(id, stamp: stamp), isDirectory: true)
        try FileManager.default.createDirectory(at: item, withIntermediateDirectories: true)
        for part in ["a", "b"] {
            let file = item.appendingPathComponent("\(itemName(id, stamp: stamp))-\(part).md")
            try writeCoordinated(probeContent(id, stamp: stamp, part: part), to: file)
        }
        return item
    }

    /// Unique per run, so a restored file's SHA-256 can only match its own
    /// original.
    static func probeContent(_ id: TrashProbeCaseID, stamp: String, part: String = "") -> Data {
        Data("""
        ---
        pinkha_trash_probe: \(id.rawValue)
        ---
        Throwaway file made by Pinkha's trash probe (\(stamp)\(part.isEmpty ? "" : ", part \(part)")).
        Safe to delete. \(UUID().uuidString)

        """.utf8)
    }

    static func writeCoordinated(_ data: Data, to url: URL) throws {
        var coordinationError: NSError?
        var writeError: (any Error)?
        NSFileCoordinator(filePresenter: nil)
            .coordinate(writingItemAt: url, options: .forReplacing, error: &coordinationError) { target in
                do { try data.write(to: target, options: .atomic) } catch { writeError = error }
            }
        if let coordinationError { throw coordinationError }
        if let writeError { throw writeError }
    }

    /// T6's phantom: wait for the file to upload, evict the local copy, and
    /// return whatever now stands for it on disk — the original name marked
    /// not downloaded, or an `.X.icloud` placeholder (the open question of D3).
    static func makePhantom(_ file: URL, uploadTimeout: TimeInterval = TrashProbe.uploadTimeout,
                            notes: inout [String]) -> URL? {
        let uploadDeadline = Date().addingTimeInterval(uploadTimeout)
        while state(of: file).isUploaded != true {
            guard Date() < uploadDeadline else {
                notes.append("Not uploaded to iCloud after \(Int(uploadTimeout)) s, so it cannot be evicted.")
                return nil
            }
            Thread.sleep(forTimeInterval: 1)
        }
        do {
            try FileManager.default.evictUbiquitousItem(at: file)
        } catch {
            notes.append("evictUbiquitousItem failed: \(TrashProbeError(error).message)")
            return nil
        }
        let placeholder = file.deletingLastPathComponent()
            .appendingPathComponent(".\(file.lastPathComponent).icloud")
        let evictionDeadline = Date().addingTimeInterval(evictionTimeout)
        while Date() < evictionDeadline {
            let original = state(of: file)
            let placeholderExists = FileManager.default.fileExists(atPath: placeholder.path)
            if placeholderExists {
                notes.append("Phantom form: an .icloud placeholder (\(placeholder.lastPathComponent)); original path exists = \(original.exists).")
                return placeholder
            }
            if original.exists && original.downloadingStatus != URLUbiquitousItemDownloadingStatus.current.rawValue {
                notes.append("Phantom form: the real name, downloading status \(original.downloadingStatus ?? "nil").")
                return file
            }
            Thread.sleep(forTimeInterval: 0.5)
        }
        notes.append("The eviction did not show on disk after \(Int(evictionTimeout)) s.")
        return nil
    }

    // MARK: Observing

    static func state(of url: URL) -> TrashProbeItemState {
        var fresh = url
        fresh.removeAllCachedResourceValues()
        var isDirectory: ObjCBool = false
        let exists = FileManager.default.fileExists(atPath: fresh.path, isDirectory: &isDirectory)
        let values = try? fresh.resourceValues(forKeys: [
            .isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey, .ubiquitousItemIsUploadedKey,
        ])
        let status = values?.ubiquitousItemDownloadingStatus
        // Reading a file that is not downloaded would download it, and turn
        // T6's phantom back into an ordinary file before it is trashed.
        let readable = exists && (status == nil || status == .current)
        let digest = readable ? (isDirectory.boolValue ? folderDigest(fresh) : fileDigest(fresh)) : nil
        return TrashProbeItemState(path: fresh.path, exists: exists, sha256: digest,
                                   isUbiquitous: values?.isUbiquitousItem,
                                   downloadingStatus: status?.rawValue,
                                   isUploaded: values?.ubiquitousItemIsUploaded)
    }

    static func fileDigest(_ url: URL) -> String? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return hex(SHA256.hash(data: data))
    }

    /// A folder hashed as a whole: sorted `relative-path\0sha256\n` lines.
    static func folderDigest(_ url: URL) -> String? {
        guard let enumerator = FileManager.default.enumerator(at: url, includingPropertiesForKeys: [.isRegularFileKey])
        else { return nil }
        let base = url.standardizedFileURL.path
        var lines: [String] = []
        for case let file as URL in enumerator {
            guard (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
                  let digest = fileDigest(file) else { continue }
            let relative = String(file.standardizedFileURL.path.dropFirst(base.count))
            lines.append("\(relative)\u{0}\(digest)\n")
        }
        return hex(SHA256.hash(data: Data(lines.sorted().joined().utf8)))
    }

    static func hex(_ digest: SHA256.Digest) -> String {
        digest.map { String(format: "%02x", $0) }.joined()
    }

    static func caseSensitive(_ url: URL) -> Bool? {
        (try? url.resourceValues(forKeys: [.volumeSupportsCaseSensitiveNamesKey]))?
            .volumeSupportsCaseSensitiveNames
    }

    static func describe(_ value: Bool?) -> String {
        value.map { String($0) } ?? "unknown"
    }

    /// `NWPath.Status` right now, waiting at most two seconds for the first
    /// answer.
    public static func networkStatus() -> String {
        let monitor = NWPathMonitor()
        let answer = OSAllocatedUnfairLock<String>(initialState: "unknown")
        let received = DispatchSemaphore(value: 0)
        monitor.pathUpdateHandler = { path in
            let status = switch path.status {
            case .satisfied: "satisfied"
            case .unsatisfied: "unsatisfied"
            case .requiresConnection: "requiresConnection"
            @unknown default: "unknown"
            }
            answer.withLock { $0 = status }
            received.signal()
        }
        monitor.start(queue: DispatchQueue(label: "com.gloiiire.pinkha.trash-probe.network"))
        _ = received.wait(timeout: .now() + 2)
        monitor.cancel()
        return answer.withLock { $0 }
    }

    /// One line per case, same keys as the JSON report.
    static var logEncoder: JSONEncoder {
        let encoder = TrashProbeReport.encoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return encoder
    }

    static func logResult(_ result: TrashProbeCaseResult) {
        let line = (try? String(decoding: logEncoder.encode(result), as: UTF8.self)) ?? result.caseId.rawValue
        log.notice("\(line, privacy: .public)")
    }

    // MARK: The report

    public static func deviceModel() -> String {
        var info = utsname()
        uname(&info)
        return withUnsafeBytes(of: &info.machine) { raw in
            String(decoding: raw.prefix { $0 != 0 }, as: UTF8.self)
        }
    }

    public static func appBuild() -> String {
        let info = Bundle.main.infoDictionary
        return "\(info?["CFBundleShortVersionString"] as? String ?? "?")+\(info?["CFBundleVersion"] as? String ?? "?")"
    }

    /// `Documents/Diagnostics/` of the iCloud container, next to
    /// `LaunchCensus`'s ledger; without iCloud, `Documents/Diagnostics/` of the
    /// sandbox — not `LaunchCensus`'s Application Support fallback, because
    /// the human has to reach this file from Files. Never call from the main
    /// thread.
    public static func reportDirectory() throws -> URL {
        let fm = FileManager.default
        let documents: URL
        if let cloud = fm.url(forUbiquityContainerIdentifier: nil) {
            documents = cloud.appendingPathComponent("Documents", isDirectory: true)
        } else if let local = fm.urls(for: .documentDirectory, in: .userDomainMask).first {
            documents = local
        } else {
            throw CocoaError(.fileNoSuchFile)
        }
        let directory = documents.appendingPathComponent("Diagnostics", isDirectory: true)
        try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    /// Writes the report under a name fixed by the run's start, so each case
    /// overwrites the same file.
    public static func write(_ report: TrashProbeReport, into directory: URL) throws -> URL {
        let url = directory.appendingPathComponent(TrashProbeReport.fileName(for: report.startedAt))
        try writeCoordinated(try report.encoded(), to: url)
        return url
    }
}
#endif
