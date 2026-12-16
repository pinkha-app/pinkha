import Foundation
import os

// The change signals of an open vault (PHASE-2-VAULT-APP § 3.3, § 3.4):
//
//   A. an `NSFilePresenter` on the vault root    every vault
//   B. an `NSMetadataQuery` on our container     Pinkha's iCloud vault only
//   C. a full refresh at `scenePhase == .active` every vault (the safety net)
//
// A signal only marks paths dirty and re-arms a timer. 500 ms after the
// last one, the batch goes to `refresh_vault`, off the main thread. No
// callback here ever calls Rust synchronously, nor coordinates anything:
// the presenter's queue could be what a coordinated write is waiting for
// (§ 1.5, rule 5).

/// What the next refresh reads again.
public enum VaultChangeBatch: Equatable, Sendable {
    /// The whole vault (`refresh_vault(nil)`).
    case everything
    /// These vault paths, sorted.
    case paths([String])

    /// The argument `refresh_vault` takes.
    public var refreshArgument: [String]? {
        switch self {
        case .everything: nil
        case .paths(let paths): paths
        }
    }
}

/// Dirty paths and their debounce. Thread-safe: presenter callbacks,
/// the metadata query and the main actor all mark it.
public final class VaultChangeQueue: @unchecked Sendable {
    // `@unchecked`: every mutable property is guarded by `lock`.
    private let lock = NSLock()
    private var dirty: Set<String> = []
    private var everything = false
    private var generation = 0
    private var handler: (@Sendable (VaultChangeBatch) -> Void)?
    private let delay: DispatchTimeInterval
    private let queue = DispatchQueue(label: "com.gloiiire.pinkha.vault.changes")

    public init(delay: DispatchTimeInterval = .milliseconds(500)) {
        self.delay = delay
    }

    /// Who receives each batch, on a private queue. Set it before the
    /// first signal; batches marked before are delivered once it is set.
    public func setHandler(_ handler: (@Sendable (VaultChangeBatch) -> Void)?) {
        lock.withLock { self.handler = handler }
    }

    /// A path changed; `nil` (or `""`, the vault itself): anything may have.
    public func mark(_ path: String?) {
        let armed = lock.withLock { () -> Int in
            if let path, !path.isEmpty { dirty.insert(path) } else { everything = true }
            generation &+= 1
            return generation
        }
        queue.asyncAfter(deadline: .now() + delay) { [weak self] in
            self?.fire(ifStill: armed)
        }
    }

    public func mark(_ paths: [String]) {
        for path in paths { mark(path) }
    }

    /// The batch marked so far, emptied. `nil` when nothing is dirty.
    public func take() -> VaultChangeBatch? {
        lock.withLock {
            defer { dirty.removeAll(); everything = false }
            if everything { return .everything }
            return dirty.isEmpty ? nil : .paths(dirty.sorted())
        }
    }

    private func fire(ifStill armed: Int) {
        let handler = lock.withLock { () -> (@Sendable (VaultChangeBatch) -> Void)? in
            generation == armed ? self.handler : nil
        }
        guard let handler, let batch = take() else { return }
        handler(batch)
    }
}

/// Signal A. Every method is quick: it marks and returns (§ 3.4).
public final class VaultPresenter: NSObject, NSFilePresenter, @unchecked Sendable {
    // `@unchecked`: immutable after `init`; `VaultChangeQueue` is thread-safe.
    public let root: URL
    let changes: VaultChangeQueue

    public let presentedItemOperationQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "com.gloiiire.pinkha.vault.presenter"
        // Serial, and never the main queue (doc `presentedItemOperationQueue`).
        queue.maxConcurrentOperationCount = 1
        return queue
    }()

    public var presentedItemURL: URL? { root }

    init(root: URL, changes: VaultChangeQueue) {
        self.root = root
        self.changes = changes
    }

    private func mark(_ url: URL) {
        changes.mark(VaultPaths.relative(url, under: root))
    }

    public func presentedSubitemDidChange(at url: URL) { mark(url) }

    public func presentedSubitemDidAppear(at url: URL) { mark(url) }

    public func presentedSubitem(at oldURL: URL, didMoveTo newURL: URL) {
        mark(oldURL)
        mark(newURL)
    }

    public func presentedSubitem(at url: URL, didGain version: NSFileVersion) { mark(url) }

    public func presentedSubitem(at url: URL, didResolve version: NSFileVersion) { mark(url) }

    public func accommodatePresentedSubitemDeletion(at url: URL, completionHandler: @escaping @Sendable (Error?) -> Void) {
        mark(url)
        // At once: « failure to execute the block could stall threads in
        // your application or in other processes » (its documentation).
        completionHandler(nil)
    }

    public func presentedItemDidChange() { changes.mark(nil) }

    public func presentedItemDidMove(to newURL: URL) { changes.mark(nil) }

    public func accommodatePresentedItemDeletion(completionHandler: @escaping @Sendable (Error?) -> Void) {
        changes.mark(nil)
        completionHandler(nil)
    }

    public func relinquishPresentedItem(toWriter writer: @escaping @Sendable ((@Sendable () -> Void)?) -> Void) {
        writer(nil)
    }
}

/// Signal B, for Pinkha's iCloud vault: the query sees placeholders by
/// their real name and deletions (`NSMetadataQueryUpdateRemovedItemsKey`)
/// better than anything else (§ 3.3). Not for a picked folder: the scope
/// meant for one returns nothing (FB9631965).
final class VaultMetadataQuery: @unchecked Sendable {
    // `@unchecked`: the query is only touched on `queue`.
    private let root: URL
    private let changes: VaultChangeQueue
    private let queue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "com.gloiiire.pinkha.vault.metadata"
        queue.maxConcurrentOperationCount = 1
        return queue
    }()
    private var query: NSMetadataQuery?
    private var observer: NSObjectProtocol?

    init(root: URL, changes: VaultChangeQueue) {
        self.root = root
        self.changes = changes
    }

    func start() {
        // `start()` must run on the query's operation queue or the main
        // thread (its documentation).
        queue.addOperation { [self] in
            guard query == nil else { return }
            let query = NSMetadataQuery()
            query.searchScopes = [NSMetadataQueryUbiquitousDocumentsScope]
            query.predicate = NSPredicate(format: "%K LIKE '*'", NSMetadataItemFSNameKey)
            query.operationQueue = queue
            observer = NotificationCenter.default.addObserver(
                forName: .NSMetadataQueryDidUpdate, object: query, queue: queue
            ) { [weak self] note in
                self?.handle(note.userInfo, query: query)
            }
            self.query = query
            if !query.start() {
                VaultRegistry.log.error("the vault's metadata query did not start")
            }
        }
    }

    func stop() {
        queue.addOperation { [self] in
            query?.stop()
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            query = nil
        }
    }

    private func handle(_ info: [AnyHashable: Any]?, query: NSMetadataQuery) {
        query.disableUpdates()
        defer { query.enableUpdates() }
        let keys = [NSMetadataQueryUpdateAddedItemsKey, NSMetadataQueryUpdateChangedItemsKey,
                    NSMetadataQueryUpdateRemovedItemsKey]
        for key in keys {
            for item in info?[key] as? [NSMetadataItem] ?? [] {
                guard let url = item.value(forAttribute: NSMetadataItemURLKey) as? URL,
                      let path = VaultPaths.relative(url, under: root), !path.isEmpty
                else { continue }  // outside the vault: Snapshots/, Diagnostics/
                changes.mark(path)
            }
        }
    }
}

/// The signals of one open vault, and their lifecycle: a presenter left
/// registered in the background can deadlock another process, and the
/// app « may be terminated by the system » (doc `NSFileCoordinator`).
public final class VaultWatcher: @unchecked Sendable {
    // `@unchecked`: every mutable property is guarded by `lock`; the rest
    // is immutable.
    public let presenter: VaultPresenter
    public let changes: VaultChangeQueue
    private let query: VaultMetadataQuery?
    private let root: URL
    private let lock = NSLock()
    private var active = false
    private var sweeper: ICloudConflictSweeping?
    private let sweepSchedule: ConflictSweepSchedule
    private let now: @Sendable () -> Date
    private let runSweep: @Sendable (@escaping @Sendable () -> Void) -> Void
    private var lastSweep: Date?
    /// Bumped by `pause` and by each new sweep: a sweep whose generation
    /// is no longer current stops.
    private var sweepGeneration = 0

    /// `sweepSchedule`, `now` and `runSweep` exist for tests: the clock,
    /// and where `resume` sends the sweep (off its thread: one iCloud
    /// round trip per file).
    public init(
        root: URL, watchesContainer: Bool, changes: VaultChangeQueue = VaultChangeQueue(),
        sweepSchedule: ConflictSweepSchedule = ConflictSweepSchedule(),
        now: @escaping @Sendable () -> Date = { Date() },
        runSweep: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void = {
            DispatchQueue.global(qos: .utility).async(execute: $0)
        }
    ) {
        self.root = root
        self.changes = changes
        self.sweepSchedule = sweepSchedule
        self.now = now
        self.runSweep = runSweep
        presenter = VaultPresenter(root: root, changes: changes)
        query = watchesContainer ? VaultMetadataQuery(root: root, changes: changes) : nil
    }

    /// For an iCloud vault: what sweeps its conflicts after a return to the
    /// app (§ 3.7). The walk at opening has just asked every file, so the
    /// first sweep is due one interval from now.
    public func attachConflictSweep(_ sweeper: ICloudConflictSweeping) {
        lock.withLock {
            self.sweeper = sweeper
            lastSweep = now()
        }
    }

    /// At opening and at `.active`. The caller refreshes the whole vault
    /// right after: nothing that happened while paused was notified.
    public func resume() {
        let starting = lock.withLock { () -> Bool in
            defer { active = true }
            return !active
        }
        guard starting else { return }
        NSFileCoordinator.addFilePresenter(presenter)
        query?.start()
        runSweep { [weak self] in
            self?.sweepConflictsIfDue()
        }
    }

    /// At `.background`, and when the vault closes. Stops a running sweep.
    public func pause() {
        let stopping = lock.withLock { () -> Bool in
            defer { active = false }
            sweepGeneration &+= 1
            return active
        }
        guard stopping else { return }
        NSFileCoordinator.removeFilePresenter(presenter)
        query?.stop()
    }

    /// A conflict version can come while the app is away and the file keeps
    /// its date: no signal, and the walk reuses its last answer. So after
    /// a return, at most once per interval, every file is asked again and
    /// the changed ones go to the next refresh. Blocking. Returns the
    /// paths marked, `nil` when no sweep ran or it was stopped.
    @discardableResult
    func sweepConflictsIfDue() -> [String]? {
        let started = lock.withLock { () -> (ICloudConflictSweeping, Int)? in
            guard active, let sweeper, sweepSchedule.isDue(lastSweep: lastSweep, now: now()) else { return nil }
            sweepGeneration &+= 1
            return (sweeper, sweepGeneration)
        }
        guard let (sweeper, generation) = started else { return nil }
        let isCancelled = { [self] in lock.withLock { sweepGeneration != generation || !active } }
        let changed = sweeper.sweepConflicts(isCancelled: isCancelled)
        // A stopped sweep leaves `lastSweep` alone: the next return retries.
        let finished = lock.withLock { () -> Bool in
            guard sweepGeneration == generation, active else { return false }
            lastSweep = now()
            return true
        }
        guard finished else { return nil }
        if !changed.isEmpty {
            VaultRegistry.log.notice("the conflict sweep found \(changed.count, privacy: .public) changed files")
            changes.mark(changed)
        }
        return changed
    }

    public var isActive: Bool { lock.withLock { active } }

    /// Asks iCloud for every leaf, book and shelf file of Pinkha's vault
    /// that is not on the device: « the number of files is small and each
    /// file is itself relatively small » (§ 3.2). Images wait to be shown.
    /// Blocking: from a detached task.
    public static func downloadAhead(root: URL, iCloud: ICloudStatusSource = SystemICloudStatusSource()) {
        // A ghost by its name, or by the dataless flag: nothing asked of
        // the iCloud daemon file by file (§ 3.7). Asking an item that is
        // already here to download does nothing.
        guard let enumerator = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey])
        else { return }
        var asked = 0
        for case let url as URL in enumerator {
            let name = url.lastPathComponent
            let real = VaultPlaceholder.realName(ofPlaceholderNamed: name) ?? name
            guard real.hasSuffix(".md") || real.hasSuffix(".base") || real == ".pinkha.yaml" else { continue }
            let isPlaceholder = real != name
            guard isPlaceholder || iCloud.isDataless(at: url) else { continue }
            let target = isPlaceholder ? url.deletingLastPathComponent().appendingPathComponent(real) : url
            if (try? FileManager.default.startDownloadingUbiquitousItem(at: target)) != nil { asked += 1 }
        }
        if asked > 0 {
            VaultRegistry.log.notice("asked iCloud for \(asked, privacy: .public) files of the vault")
        }
    }
}
