import Darwin
import Foundation
import PinkhaFFI

/// The files of one vault as Rust's store reaches them: every operation
/// under `NSFileCoordinator`, so that iCloud and other apps (Obsidian,
/// Files) see our reads and writes, and we see theirs (PHASE-2-VAULT-APP
/// § 1.6).
///
/// Rust calls these methods **on its own thread and waits** (§ 1.5): on the
/// main thread when Swift called `PinkhaApi` from `@MainActor`. Hence:
///
/// - no state is mutated after `init`, nothing hops to the main actor, and
///   nothing here calls back into `PinkhaApi`;
/// - one `NSFileCoordinator` per operation, created on the calling thread,
///   with the vault's presenter so that it is never told of our own writes;
/// - an iCloud placeholder is never read nor written: its download is asked
///   for, and `NotDownloaded` thrown at once — a coordinated read of a
///   placeholder would block until the download ends (§ 3.2);
/// - nothing deletes a user file: `move_to_trash` hands an item to the
///   system trash, `remove_empty_dir` is `rmdir(2)`, which refuses any
///   folder that holds something, even a hidden placeholder.
///
/// The security scope of a picked folder is opened and closed by whoever
/// owns the vault's lifetime (`VaultRegistry`), not here: one access per
/// vault, not one per file (§ 2.3).
public final class CoordinatedVaultFiles: VaultFiles, ICloudConflictSweeping, @unchecked Sendable {
    // `@unchecked`: every stored property is immutable, or guards its own
    // state (`ledger`, `lastWalkReport`). The presenter is
    // only handed to `NSFileCoordinator(filePresenter:)`, which Apple
    // documents for use from any thread.

    public let root: URL
    private let presenter: NSFilePresenter?
    /// Whether the vault lies in iCloud, asked once. Each iCloud key of a
    /// file is a call to the iCloud daemon: walking 2,525 entries took
    /// 3.5 s with them and 26 ms without, and in the background longer than
    /// iOS's grace period (PHASE-2-VAULT-APP § 7.3). Outside iCloud their
    /// answer is always « not ubiquitous », for the root and everything
    /// under it — a walk never follows a symbolic link out.
    let inICloud: Bool
    /// Inside iCloud, the keys are asked only where the answer may have
    /// changed since the last time (`ICloudStatusLedger`, § 3.7).
    let iCloud: ICloudStatusSource
    let ledger = ICloudStatusLedger()

    /// How a batch of `readMany` is granted: `coordinate(with:queue:byAccessor:)`.
    /// Replaced only by tests, which make a grant fail.
    typealias Grant = @Sendable (
        NSFileCoordinator, [NSFileAccessIntent], OperationQueue, @escaping @Sendable (Error?) -> Void
    ) -> Void
    private let grant: Grant

    /// `iCloud` and `inICloud` exist for tests: the simulator has no
    /// iCloud account, so a test plays one. `nil` asks the root.
    public convenience init(
        root: URL, presenter: NSFilePresenter? = nil,
        iCloud: ICloudStatusSource = SystemICloudStatusSource(), inICloud: Bool? = nil
    ) {
        self.init(
            root: root, presenter: presenter, iCloud: iCloud, inICloud: inICloud,
            grant: { coordinator, intents, queue, accessor in
                coordinator.coordinate(with: intents, queue: queue, byAccessor: accessor)
            })
    }

    init(
        root: URL, presenter: NSFilePresenter?, iCloud: ICloudStatusSource, inICloud: Bool?, grant: @escaping Grant
    ) {
        self.root = root.standardizedFileURL
        self.presenter = presenter
        self.iCloud = iCloud
        self.inICloud = inICloud
            ?? ((try? self.root.resourceValues(forKeys: [.isUbiquitousItemKey]))?.isUbiquitousItem == true)
        self.grant = grant
    }

    // MARK: - VaultFiles

    public func read(path: String) throws -> Data {
        let coordinator = makeCoordinator()
        return try readContents(path, at: try resolve(path), coordinator: coordinator, ghostCheck: .askICloud)
    }

    /// How many files one coordinated grant of `readMany` covers (§ 1.6 ter).
    /// Not one grant for the whole vault: a grant that fails — a file that
    /// cannot be downloaded — fails every file it covers, and they are then
    /// read again one by one; and while the reads run, coordinated writers of
    /// those files wait. 250 files read in ~5 ms. Batches of 100, 250 or
    /// 2,500 cost the same per file (§ 7.3).
    static let readBatchSize = 250

    /// The coordinations `readMany` made: the tests' guard (#482).
    let readCoordinations = LockedValue(ReadCoordinations())

    public func readMany(paths: [String]) throws -> [VaultRead] {
        // Every file gets its own coordinated read, as Apple requires — a
        // coordinated read of the folder does not make the writers of its
        // files wait (§ 1.6 ter). But the reads of a batch are granted in one
        // `coordinate(with:queue:byAccessor:)` call: 0.87–0.97 s for 2,442
        // files of iCloud Drive, against 2.1–3.0 s with one call per file
        // inside a `prepare` (§ 7.3).
        let started = ContinuousClock.now
        let before = readCoordinations.get()
        var resolver = VaultPaths.Resolver(root: root)
        var outcomes: [VaultRead] = []
        outcomes.reserveCapacity(paths.count)
        var start = paths.startIndex
        while start < paths.endIndex {
            let end = min(start + Self.readBatchSize, paths.endIndex)
            outcomes += readBatch(Array(paths[start..<end]), resolver: &resolver)
            start = end
        }
        Self.logBatch(outcomes, coordinations: readCoordinations.get().since(before), elapsed: ContinuousClock.now - started)
        return outcomes
    }

    /// One line per `readMany`: what step D6 reads on the iPhone (§ 8.3).
    private static func logBatch(_ outcomes: [VaultRead], coordinations: ReadCoordinations, elapsed: Duration) {
        let read = outcomes.filter { $0.contents != nil }.count
        let ghosts = outcomes.filter { if case .NotDownloaded = $0.failure { true } else { false } }.count
        let ms = elapsed.components.seconds * 1000 + elapsed.components.attoseconds / 1_000_000_000_000_000
        ICloudWalkReport.log.notice("readMany: \(outcomes.count, privacy: .public) files, \(read, privacy: .public) read, \(ghosts, privacy: .public) not downloaded, \(coordinations.batches, privacy: .public) batches, \(coordinations.singles, privacy: .public) singles, \(ms, privacy: .public) ms")
    }

    /// One batch of `readMany`, its outcomes in the order of `paths`.
    private func readBatch(_ paths: [String], resolver: inout VaultPaths.Resolver) -> [VaultRead] {
        var outcomes = [VaultRead?](repeating: nil, count: paths.count)
        var wanted: [GrantedRead] = []
        // Ghosts are refused before the grant, which would otherwise wait
        // for their download — and fail the whole batch without network.
        // Checked batch by batch, just before its grant: the window in which
        // a file can be evicted unseen stays a batch wide.
        for (index, path) in paths.enumerated() {
            do {
                guard let url = resolver.resolve(path) else { throw outsideTheVault(path) }
                try checkReadable(path, at: url, ghostCheck: .filterFirst)
                wanted.append(GrantedRead(index: index, path: path, url: url))
            } catch {
                outcomes[index] = VaultRead(path: path, contents: nil, failure: VaultIoErrorMapping.map(error, path: path))
            }
        }
        if !wanted.isEmpty {
            for read in readGranted(wanted) {
                outcomes[read.index] = read.outcome
            }
        }
        return zip(paths, outcomes).map { path, outcome in
            // Every path has its outcome; this one never happens.
            outcome ?? VaultRead(path: path, contents: nil, failure: .Other(detail: "`\(path)` was not read"))
        }
    }

    private struct GrantedRead {
        let index: Int
        let path: String
        let url: URL
        var outcome: VaultRead?
    }

    /// Reads `wanted` under one coordinated grant. When the grant fails for
    /// a reason other than a cancellation, each file is read again under its
    /// own coordination, so that one file's failure stays its own.
    private func readGranted(_ wanted: [GrantedRead]) -> [GrantedRead] {
        let batch = GrantedBatch(wanted)
        let coordinator = makeCoordinator()
        let intents = wanted.map { NSFileAccessIntent.readingIntent(with: $0.url, options: .withoutChanges) }
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        queue.qualityOfService = Self.qualityOfCallingThread()
        let granted = DispatchSemaphore(value: 0)
        readCoordinations.update { $0.batches += 1 }
        grant(coordinator, intents, queue) { [self] error in
            defer { granted.signal() }
            if let error {
                batch.failure = error
                return
            }
            // Inside the grant, and only here: Apple's rule for the accessor.
            // `intent.url` follows a file moved while we waited.
            DatalessReads.withoutMaterializing {
                for (position, intent) in intents.enumerated() {
                    let path = batch.reads[position].path
                    batch.reads[position].outcome = readGrantedFile(path, at: intent.url)
                }
            }
        }
        // The calling thread waits, as it did in `coordinate(readingItemAt:)`.
        // A suspended app's wait is cancelled by the system (doc
        // `NSFileCoordinator`, « File Coordinators and iOS »).
        granted.wait()

        guard let failure = batch.failure else { return batch.reads }
        let mapped = VaultIoErrorMapping.map(failure, path: "")
        if case .Cancelled = mapped {
            // Every file of the batch is cancelled: the store retries, or the
            // snapshot is abandoned (§ 6.3, R7).
            return batch.reads.map { read in
                var read = read
                read.outcome = VaultRead(path: read.path, contents: nil, failure: mapped)
                return read
            }
        }
        return batch.reads.map { read in
            var read = read
            readCoordinations.update { $0.singles += 1 }
            do {
                let bytes = try readContents(read.path, at: read.url, coordinator: makeCoordinator(), ghostCheck: .askICloud)
                read.outcome = VaultRead(path: read.path, contents: bytes, failure: nil)
            } catch {
                read.outcome = VaultRead(path: read.path, contents: nil, failure: VaultIoErrorMapping.map(error, path: read.path))
            }
            return read
        }
    }

    /// One file inside a granted batch. A file evicted after its check is
    /// refused by the I/O policy, not downloaded.
    private func readGrantedFile(_ path: String, at url: URL) -> VaultRead {
        do {
            return VaultRead(path: path, contents: try Data(contentsOf: url), failure: nil)
        } catch where DatalessReads.isRefusal(error) {
            return VaultRead(path: path, contents: nil, failure: startDownload(path, url))
        } catch {
            return VaultRead(path: path, contents: nil, failure: VaultIoErrorMapping.map(error, path: path))
        }
    }

    /// The accessor's queue runs at the caller's quality of service: a
    /// semaphore does not lend the waiting thread's priority.
    static func qualityOfCallingThread() -> QualityOfService {
        QualityOfService(rawValue: Int(qos_class_self().rawValue)) ?? .default
    }

    /// The batch between the calling thread and the accessor's queue.
    private final class GrantedBatch: @unchecked Sendable {
        // `@unchecked`: the accessor writes while the calling thread waits on
        // the semaphore, and the calling thread reads after it — the
        // semaphore orders the two.
        var reads: [GrantedRead]
        var failure: Error?

        init(_ reads: [GrantedRead]) { self.reads = reads }
    }

    public func writeAtomic(path: String, contents: Data, expectedFingerprint: String?) throws {
        let url = try resolve(path)
        try refusePlaceholder(path, url)
        let fileManager = FileManager.default
        let existed = fileManager.fileExists(atPath: url.path)
        let coordinator = makeCoordinator()
        try coordinateWrite(coordinator, url, options: existed ? .forReplacing : [], path: path) { target in
            // Again, inside the lock: iCloud may have evicted it meanwhile.
            try refusePlaceholder(path, target)
            let exists = fileManager.fileExists(atPath: target.path)
            if let expectedFingerprint {
                // Read inside the coordinated write: nobody can change the
                // file between this comparison and the replacement (§ 4.3).
                guard exists,
                      let current = try? Data(contentsOf: target),
                      VaultFingerprint.of(current) == expectedFingerprint
                else { throw VaultIoError.Changed(path: path) }
            }
            try fileManager.createDirectory(
                at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            if exists {
                // `replaceItemAt` keeps the file's iCloud record; removing it
                // and moving a new one in would make another record (§ 1.6).
                let scratch = try fileManager.url(
                    for: .itemReplacementDirectory, in: .userDomainMask,
                    appropriateFor: target, create: true)
                defer { try? fileManager.removeItem(at: scratch) }
                let staged = scratch.appendingPathComponent(target.lastPathComponent)
                try contents.write(to: staged)
                _ = try fileManager.replaceItemAt(target, withItemAt: staged)
            } else {
                try contents.write(to: target, options: .atomic)
            }
        }
    }

    public func copyIn(source: String, path: String) throws {
        let url = try resolve(path)
        let coordinator = makeCoordinator()
        try coordinateWrite(coordinator, url, options: [], path: path) { target in
            let fileManager = FileManager.default
            guard !fileManager.fileExists(atPath: target.path) else { throw VaultIoError.AlreadyExists(path: path) }
            let folder = target.deletingLastPathComponent()
            try fileManager.createDirectory(at: folder, withIntermediateDirectories: true)
            // A copy cut short never has the name a leaf looks for.
            let unfinished = folder.appendingPathComponent(".pinkha-tmp-\(UUID().uuidString)")
            do {
                try fileManager.copyItem(at: URL(fileURLWithPath: source), to: unfinished)
                try fileManager.moveItem(at: unfinished, to: target)
            } catch {
                try? fileManager.removeItem(at: unfinished)
                throw error
            }
        }
    }

    /// The vault's file to a file of the device — a picture another device
    /// shared (#659). Read under coordination like `read`; a placeholder is
    /// not read, its download is asked for (`NotDownloaded`). Copied through
    /// a temporary name, so the device never holds half a file under the
    /// name it looks for, and never over a file already there.
    public func copyOut(path: String, destination: String) throws {
        let url = try resolve(path)
        let target = URL(fileURLWithPath: destination)
        let fileManager = FileManager.default
        guard !fileManager.fileExists(atPath: target.path) else { throw VaultIoError.AlreadyExists(path: path) }
        try checkReadable(path, at: url, ghostCheck: .askICloud)
        let coordinator = makeCoordinator()
        try coordinateRead(coordinator, url, options: .withoutChanges, path: path) { source in
            let folder = target.deletingLastPathComponent()
            try fileManager.createDirectory(at: folder, withIntermediateDirectories: true)
            let unfinished = folder.appendingPathComponent(".pinkha-tmp-\(UUID().uuidString)")
            do {
                try fileManager.copyItem(at: source, to: unfinished)
                try fileManager.moveItem(at: unfinished, to: target)
            } catch {
                try? fileManager.removeItem(at: unfinished)
                throw error
            }
        }
    }

    public func createDirAll(path: String) throws {
        let url = try resolve(path)
        let lock = path.isEmpty ? url : url.deletingLastPathComponent()
        let coordinator = makeCoordinator()
        try coordinateWrite(coordinator, lock, options: [], path: path) { _ in
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        }
    }

    public func list(dir: String) throws -> [VaultWalkEntry] {
        try entries(under: dir, recursive: false)
    }

    public func walk(dir: String) throws -> [VaultWalkEntry] {
        try entries(under: dir, recursive: true)
    }

    public func stat(path: String) throws -> VaultStat? {
        let url = try resolve(path)
        switch locate(url) {
        case .missing:
            return nil
        case .placeholder(let stub):
            return placeholderEntry(stub: stub, parent: VaultPaths.parent(of: path))?.stat
        case .present:
            let coordinator = makeCoordinator()
            // Metadata only: a coordinated read without this option would
            // wait for a placeholder to download.
            return try coordinateRead(coordinator, url, options: .immediatelyAvailableMetadataOnly, path: path) { target in
                let values = try target.resourceValues(forKeys: Self.localStatKeys)
                // Always asked, never taken from the ledger: a `stat` is how
                // a signal (`didGain`, an opened leaf) learns the truth.
                return try self.iCloudStat(of: target, path: path, local: Self.stat(of: values), plan: .ask)
            }
        }
    }

    public func rename(from: String, to: String) throws {
        let source = try resolve(from)
        let target = try resolve(to)
        switch locate(source) {
        case .missing: throw VaultIoError.NotFound(path: from)
        case .placeholder: throw startDownload(from, source)
        case .present: break
        }
        if case .missing = locate(target) {} else { throw VaultIoError.AlreadyExists(path: to) }
        let fileManager = FileManager.default
        let coordinator = makeCoordinator()
        var coordinationError: NSError?
        var failure: Error?
        // Both paths in one call: the canonical lock order that keeps two
        // moves from deadlocking each other (§ 1.5, rule 6).
        coordinator.coordinate(
            writingItemAt: source, options: .forMoving,
            writingItemAt: target, options: .forReplacing,
            error: &coordinationError
        ) { movingFrom, movingTo in
            do {
                guard case .missing = locate(movingTo) else { throw VaultIoError.AlreadyExists(path: to) }
                try fileManager.createDirectory(
                    at: movingTo.deletingLastPathComponent(), withIntermediateDirectories: true)
                // `willMoveTo` does nothing on iOS, but `didMoveTo` must balance it.
                coordinator.item(at: movingFrom, willMoveTo: movingTo)
                // `moveItem` itself refuses an existing destination.
                try fileManager.moveItem(at: movingFrom, to: movingTo)
                coordinator.item(at: movingFrom, didMoveTo: movingTo)
            } catch {
                failure = error
            }
        }
        if let coordinationError { throw VaultIoErrorMapping.map(coordinationError, path: from) }
        if let failure {
            let mapped = VaultIoErrorMapping.map(failure, path: from)
            if case .AlreadyExists = mapped { throw VaultIoError.AlreadyExists(path: to) }
            throw mapped
        }
    }

    public func moveToTrash(path: String) throws -> String? {
        guard !path.isEmpty else {
            throw VaultIoError.Other(detail: "the vault itself never goes to the trash")
        }
        let url = try resolve(path)
        switch locate(url) {
        case .missing: throw VaultIoError.NotFound(path: path)
        case .placeholder: throw startDownload(path, url)
        case .present: break
        }
        let coordinator = makeCoordinator()
        return try coordinateWrite(coordinator, url, options: .forDeleting, path: path) { target in
            var resulting: NSURL?
            try FileManager.default.trashItem(at: target, resultingItemURL: &resulting)
            return resulting?.path
        }
    }

    public func removeEmptyDir(path: String) throws {
        guard !path.isEmpty else {
            throw VaultIoError.Other(detail: "the vault itself is never removed")
        }
        let url = try resolve(path)
        let coordinator = makeCoordinator()
        try coordinateWrite(coordinator, url, options: .forDeleting, path: path) { target in
            // `rmdir(2)`, never `removeItem`: `removeItem` empties a folder
            // first; `rmdir` fails on any content, a hidden placeholder too.
            guard Darwin.rmdir(target.path) == 0 else {
                let code = errno
                throw VaultIoErrorMapping.map(errno: code, path: path)
                    ?? VaultIoError.Other(detail: "rmdir `\(path)`: \(String(cString: strerror(code)))")
            }
        }
    }

    // MARK: - Reading

    /// How a read makes sure it is not reading a ghost, whose coordinated
    /// read would wait for the download (§ 3.2).
    private enum GhostCheck {
        /// Ask iCloud: one file, one round trip.
        case askICloud
        /// A batch: ask iCloud only about a dataless file, or one the walk
        /// found not downloaded (§ 3.7).
        case filterFirst
    }

    private func readContents(
        _ path: String, at url: URL, coordinator: NSFileCoordinator, ghostCheck: GhostCheck
    ) throws -> Data {
        try checkReadable(path, at: url, ghostCheck: ghostCheck)
        return try coordinateRead(coordinator, url, options: .withoutChanges, path: path) { target in
            try Data(contentsOf: target)
        }
    }

    /// Throws `NotFound` for nothing, `NotDownloaded` for a ghost — after
    /// asking iCloud for its bytes.
    private func checkReadable(_ path: String, at url: URL, ghostCheck: GhostCheck) throws {
        switch locate(url) {
        case .missing: throw VaultIoError.NotFound(path: path)
        case .placeholder: throw startDownload(path, url)
        case .present: break
        }
        switch ghostCheck {
        case .askICloud:
            try refusePlaceholder(path, url)
        case .filterFirst:
            let suspect = inICloud
                && (iCloud.isDataless(at: url) || ledger.entry(path: path)?.status.download == .notDownloaded)
            if suspect { try refusePlaceholder(path, url) }
        }
    }

    private func entries(under dir: String, recursive: Bool) throws -> [VaultWalkEntry] {
        let url = try resolve(dir)
        let coordinator = makeCoordinator()
        // One coordinated read of the folder, then a plain enumeration —
        // Apple's pattern in « Providing access to directories ». 2,500
        // entries take 10–11 ms (§ 7.2).
        return try coordinateRead(coordinator, url, options: .immediatelyAvailableMetadataOnly, path: dir) { folder in
            let isDirectory = try folder.resourceValues(forKeys: [.isDirectoryKey]).isDirectory
            guard isDirectory == true else {
                throw VaultIoError.Other(detail: "`\(dir)` is not a folder")
            }
            var options: FileManager.DirectoryEnumerationOptions = [.producesRelativePathURLs]
            if !recursive { options.insert(.skipsSubdirectoryDescendants) }
            var enumerationError: Error?
            // Only the local keys: they come in bulk with the enumeration.
            // The iCloud keys would not — one daemon round trip per URL,
            // listed here or not (§ 3.7).
            guard let enumerator = FileManager.default.enumerator(
                at: folder, includingPropertiesForKeys: Array(Self.localStatKeys), options: options,
                errorHandler: { _, error in
                    // Stop rather than skip: a walk that silently missed a
                    // file would let the index forget it.
                    enumerationError = error
                    return false
                })
            else { throw VaultIoError.Other(detail: "cannot enumerate `\(dir)`") }

            var real: [String: VaultWalkEntry] = [:]
            var placeholders: [String: VaultWalkEntry] = [:]
            var report = ICloudWalkReport()
            let started = ContinuousClock.now
            for case let item as URL in enumerator {
                let relative = VaultPaths.join(dir, item.relativePath)
                let values = try item.resourceValues(forKeys: Self.localStatKeys)
                if values.isSymbolicLink == true { continue }  // never followed
                let name = VaultPaths.name(of: relative)
                if values.isRegularFile == true,
                   VaultPlaceholder.realName(ofPlaceholderNamed: name) != nil,
                   let entry = placeholderEntry(stub: item, parent: VaultPaths.parent(of: relative)) {
                    placeholders[entry.path] = entry
                    report.placeholders += 1
                    continue
                }
                guard values.isRegularFile == true || values.isDirectory == true else { continue }
                var stat = Self.stat(of: values)
                if self.inICloud {
                    stat = try self.iCloudStat(of: item, path: relative, local: stat, report: &report)
                }
                real[relative] = VaultWalkEntry(path: relative, stat: stat)
            }
            if let enumerationError {
                throw VaultIoErrorMapping.map(enumerationError, path: dir)
            }
            if self.inICloud, recursive {
                // What the walk did not meet is gone: forget its answer.
                self.ledger.keepOnly(Set(real.keys), under: dir)
                self.lastWalkReport.set(report)
                if dir.isEmpty { report.publish(elapsed: ContinuousClock.now - started) }
            }
            // A file present under its real name wins over a placeholder
            // left beside it during a download.
            let merged = placeholders.merging(real) { _, present in present }
            return merged.values.sorted { $0.path < $1.path }
        }
    }

    // MARK: - Placeholders

    private enum Location {
        case present
        case placeholder(stub: URL)
        case missing
    }

    /// Whether `url` names something, a placeholder of it, or nothing.
    private func locate(_ url: URL) -> Location {
        if (try? url.checkResourceIsReachable()) == true { return .present }
        let stub = url.deletingLastPathComponent()
            .appendingPathComponent(VaultPlaceholder.placeholderName(for: url.lastPathComponent))
        if (try? stub.checkResourceIsReachable()) == true { return .placeholder(stub: stub) }
        return .missing
    }

    private func placeholderEntry(stub: URL, parent: String) -> VaultWalkEntry? {
        let plist = try? Data(contentsOf: stub)
        guard let described = VaultPlaceholder.describe(placeholderNamed: stub.lastPathComponent, plist: plist)
        else { return nil }
        let modified = (try? stub.resourceValues(forKeys: [.contentModificationDateKey]))?
            .contentModificationDate
        return VaultWalkEntry(
            path: VaultPaths.join(parent, described.name),
            stat: VaultStat(
                kind: .file, modifiedMs: modified.map(Self.milliseconds), size: described.size,
                download: .notDownloaded, hasConflicts: false))
    }

    /// The modern form of a placeholder: the file under its real name,
    /// whose status says its bytes are elsewhere.
    private func refusePlaceholder(_ path: String, _ url: URL) throws {
        if inICloud, (try? iCloud.status(at: url))?.download == .notDownloaded {
            throw startDownload(path, url)
        }
        if case .placeholder = locate(url) { throw startDownload(path, url) }
    }

    // MARK: - iCloud keys (§ 3.7)

    /// What the last full walk of an iCloud vault asked: the log's line,
    /// and the tests' count of round trips.
    let lastWalkReport = LockedValue(ICloudWalkReport())

    private func iCloudStat(
        of url: URL, path: String, local: VaultStat, plan forced: ICloudStatusLedger.Plan
    ) throws -> VaultStat {
        var report = ICloudWalkReport()
        return try iCloudStat(of: url, path: path, local: local, report: &report, plan: forced)
    }

    /// `local` with what iCloud says of it: asked, or remembered from the
    /// last time when the file has not changed since.
    private func iCloudStat(
        of url: URL, path: String, local: VaultStat, report: inout ICloudWalkReport,
        plan forced: ICloudStatusLedger.Plan? = nil
    ) throws -> VaultStat {
        report.entries += 1
        var stat = local
        guard inICloud else { return stat }
        guard local.kind == .file else {
            // A folder has no bytes to download nor versions to choose.
            stat.download = .local
            return stat
        }
        let dataless = iCloud.isDataless(at: url)
        if dataless { report.dataless += 1 }
        let plan = forced ?? ledger.plan(
            path: path, isDataless: dataless, modifiedMs: local.modifiedMs, size: local.size)
        let status: ICloudStatus
        switch plan {
        case .reuse(let remembered):
            status = remembered
        case .ask:
            status = try iCloud.status(at: url)
            report.asked += 1
            if dataless != (status.download == .notDownloaded) { report.disagreements += 1 }
            ledger.record(path: path, modifiedMs: local.modifiedMs, size: local.size, status: status)
        }
        if status.download == .notDownloaded { report.notDownloaded += 1 }
        stat.download = status.download
        stat.hasConflicts = status.hasConflicts
        return stat
    }

    /// Asks iCloud again about every file the walks remember, and gives the
    /// paths whose answer changed — a conflict version that came while the
    /// file kept its date, which no walk can see (§ 3.7). Blocking, one
    /// round trip per file: off the main thread, and stopped by
    /// `isCancelled` when the app leaves.
    public func sweepConflicts(isCancelled: () -> Bool) -> [String] {
        guard inICloud else { return [] }
        var changed: [String] = []
        for path in ledger.paths {
            if isCancelled() { break }
            // Paths a walk produced: inside the root, no `..`.
            let url = root.appendingPathComponent(path)
            guard let status = try? iCloud.status(at: url) else { continue }
            if ledger.update(path: path, status: status) { changed.append(path) }
        }
        return changed
    }

    /// Asks iCloud for the bytes and gives the error to throw now, without
    /// waiting for them (§ 3.2). The store retries once they arrive.
    private func startDownload(_ path: String, _ url: URL) -> VaultIoError {
        try? FileManager.default.startDownloadingUbiquitousItem(at: url)
        return .NotDownloaded(path: path)
    }

    // MARK: - Coordination

    private func makeCoordinator() -> NSFileCoordinator {
        NSFileCoordinator(filePresenter: presenter)
    }

    private func resolve(_ path: String) throws -> URL {
        guard let url = VaultPaths.resolve(path, under: root) else { throw outsideTheVault(path) }
        return url
    }

    private func outsideTheVault(_ path: String) -> VaultIoError {
        .Other(detail: "`\(path)` is not a path inside the vault")
    }

    private func coordinateRead<T>(
        _ coordinator: NSFileCoordinator, _ url: URL,
        options: NSFileCoordinator.ReadingOptions, path: String,
        _ body: (URL) throws -> T
    ) throws -> T {
        var coordinationError: NSError?
        var result: Result<T, Error>?
        coordinator.coordinate(readingItemAt: url, options: options, error: &coordinationError) { target in
            result = Result { try body(target) }
        }
        return try outcome(result, coordinationError, path: path)
    }

    @discardableResult
    private func coordinateWrite<T>(
        _ coordinator: NSFileCoordinator, _ url: URL,
        options: NSFileCoordinator.WritingOptions, path: String,
        _ body: (URL) throws -> T
    ) throws -> T {
        var coordinationError: NSError?
        var result: Result<T, Error>?
        coordinator.coordinate(writingItemAt: url, options: options, error: &coordinationError) { target in
            result = Result { try body(target) }
        }
        return try outcome(result, coordinationError, path: path)
    }

    private func outcome<T>(_ result: Result<T, Error>?, _ coordinationError: NSError?, path: String) throws -> T {
        // When the coordination fails the accessor never runs, and the
        // error says why (a suspended app cancels it: `Cancelled`).
        if let coordinationError { throw VaultIoErrorMapping.map(coordinationError, path: path) }
        guard let result else { throw VaultIoError.Other(detail: "the coordinated access to `\(path)` did not run") }
        do {
            return try result.get()
        } catch {
            throw VaultIoErrorMapping.map(error, path: path)
        }
    }

    // MARK: - Metadata

    static let localStatKeys: Set<URLResourceKey> = [
        .isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey,
        .contentModificationDateKey, .fileSizeKey,
    ]

    /// The local part of a stat; `iCloudStat` adds iCloud's.
    static func stat(of values: URLResourceValues) -> VaultStat {
        let isDirectory = values.isDirectory == true
        return VaultStat(
            kind: isDirectory ? .dir : .file,
            modifiedMs: values.contentModificationDate.map(milliseconds),
            size: isDirectory ? nil : values.fileSize.map { UInt64(max(0, $0)) },
            download: .notUbiquitous,
            hasConflicts: false)
    }

    static func milliseconds(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 1000).rounded(.down))
    }
}

/// What `readMany` asked of file coordination since its vault opened.
struct ReadCoordinations: Equatable, Sendable {
    /// `coordinate(with:queue:byAccessor:)` calls: one per batch.
    var batches = 0
    /// `coordinate(readingItemAt:)` calls: only after a batch's grant failed.
    var singles = 0

    func since(_ earlier: ReadCoordinations) -> ReadCoordinations {
        ReadCoordinations(batches: batches - earlier.batches, singles: singles - earlier.singles)
    }
}
