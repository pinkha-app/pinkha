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
    // `@unchecked`: `active` is guarded by `lock`; the rest is immutable.
    public let presenter: VaultPresenter
    public let changes: VaultChangeQueue
    private let query: VaultMetadataQuery?
    private let root: URL
    private let lock = NSLock()
    private var active = false

    public init(root: URL, watchesContainer: Bool, changes: VaultChangeQueue = VaultChangeQueue()) {
        self.root = root
        self.changes = changes
        presenter = VaultPresenter(root: root, changes: changes)
        query = watchesContainer ? VaultMetadataQuery(root: root, changes: changes) : nil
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
    }

    /// At `.background`, and when the vault closes.
    public func pause() {
        let stopping = lock.withLock { () -> Bool in
            defer { active = false }
            return active
        }
        guard stopping else { return }
        NSFileCoordinator.removeFilePresenter(presenter)
        query?.stop()
    }

    public var isActive: Bool { lock.withLock { active } }

    /// Asks iCloud for every leaf, book and shelf file of Pinkha's vault
    /// that is not on the device: « the number of files is small and each
    /// file is itself relatively small » (§ 3.2). Images wait to be shown.
    /// Blocking: from a detached task.
    public static func downloadAhead(root: URL) {
        let keys: [URLResourceKey] = [.isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey]
        guard let enumerator = FileManager.default.enumerator(at: root, includingPropertiesForKeys: keys) else { return }
        var asked = 0
        for case let url as URL in enumerator {
            let name = url.lastPathComponent
            let real = VaultPlaceholder.realName(ofPlaceholderNamed: name) ?? name
            guard real.hasSuffix(".md") || real.hasSuffix(".base") || real == ".pinkha.yaml" else { continue }
            let values = try? url.resourceValues(forKeys: Set(keys))
            let isPlaceholder = real != name
            let notDownloaded = values?.ubiquitousItemDownloadingStatus == .notDownloaded
            guard isPlaceholder || notDownloaded else { continue }
            let target = isPlaceholder ? url.deletingLastPathComponent().appendingPathComponent(real) : url
            if (try? FileManager.default.startDownloadingUbiquitousItem(at: target)) != nil { asked += 1 }
        }
        if asked > 0 {
            VaultRegistry.log.notice("asked iCloud for \(asked, privacy: .public) files of the vault")
        }
    }
}
