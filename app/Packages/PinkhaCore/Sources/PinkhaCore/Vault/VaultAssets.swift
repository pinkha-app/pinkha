import Foundation
import Network
import Observation
import os
import PinkhaFFI

/// Covers, pictures, PDFs and videos follow a vault to the user's other
/// devices (#659). The bytes live in two places: the device's flat folders
/// (`Pinkha/Covers`, `Pinkha/Images`), which every view reads, and the
/// vault's `_assets/`, which iCloud carries. Rust does the work
/// (`share_asset`, `catch_up_assets`, `fetch_missing_assets`); this type
/// only says when.
///
/// - **share**: each storage calls `share` right after writing a file.
/// - **catch up**: at each opening of the vault, every file the library
///   names that `_assets/` lacks is copied in — what a share missed (no
///   vault yet, app killed, iCloud refusing) and what no share saw
///   (imports, a received `.pinkha`, restored covers).
/// - **bring**: every cover and picture the library names that the device
///   lacks is copied out; those iCloud is still downloading are asked for
///   again, spaced out, for a few minutes, then at the next return to the
///   app. Videos and files over `largestBroughtUnseen` wait for their row
///   (`bring(_:)`): a device never downloads them unseen, nor keeps a second
///   copy of what nobody opened.
///
/// Nothing here ever deletes or replaces a file, on either side.
public enum VaultAssets {
    /// The vault library open now, if any: what a storage shares into.
    private static let library = OSAllocatedUnfairLock<PinkhaApi?>(initialState: nil)

    static func attach(_ api: PinkhaApi?) {
        library.withLock { $0 = api }
        // Started with the vault, so that the first row shown already knows
        // what network it is on.
        if api != nil { network.start() }
    }

    /// A vault library is open: a missing file may be fetched from it.
    public static var isOpen: Bool { library.withLock { $0 != nil } }

    /// Shares a file a storage just wrote, off the calling thread. A
    /// failure is only logged: the next catch-up retries it.
    public static func share(_ name: String, at url: URL) {
        guard let api = library.withLock({ $0 }) else { return }
        let path = url.path
        Task.detached(priority: .utility) {
            do {
                if try api.shareAsset(name: name, sourcePath: path) == .different {
                    reportDifferent(1)
                }
            } catch {
                VaultRegistry.log.error("sharing a file into the vault failed: \(String(describing: error), privacy: .public)")
            }
        }
    }

    /// What one pass did, counted.
    struct Pass: Sendable {
        var catchUp: AssetCatchUpFfi?
        var arrivals: AssetArrivalsFfi
    }

    /// Blocking: call it off the main thread.
    static func pass(_ api: PinkhaApi, catchUp: Bool) throws -> Pass {
        let covers = try CoverImageStorage.directory().path
        let images = try ImageStorage.directory().path
        var report = Pass(catchUp: nil, arrivals: AssetArrivalsFfi(fetched: 0, onTheirWay: 0, missing: 0, deferred: 0, failed: 0))
        if catchUp {
            let caught = try api.catchUpAssets(coversDir: covers, imagesDir: images)
            if caught.different > 0 { reportDifferent(caught.different) }
            report.catchUp = caught
        }
        report.arrivals = try api.fetchMissingAssets(
            coversDir: covers, imagesDir: images, maxBytes: largestBroughtUnseen)
        return report
    }

    /// The largest file the pass brings without its row being shown.
    public static let largestBroughtUnseen: UInt64 = 20 * 1024 * 1024

    /// What fetching one row's file came to.
    public enum RowFetch: Sendable, Equatable {
        case fetched
        /// iCloud still downloads it; the row stopped asking.
        case stillDownloading
        /// The vault does not have it.
        case missing
        /// A classic library: nothing to fetch from.
        case notAVault
    }

    /// Fetches the file a row shows into the device's folder, asking again,
    /// spaced out, while iCloud downloads it — until it arrives, or until
    /// the row's task is cancelled because it left the screen.
    public static func bring(_ file: String) async -> RowFetch {
        guard let api = library.withLock({ $0 }), let destination = ImageStorage.url(for: file)?.path else {
            return .notAVault
        }
        var delays = retryDelays[...]
        while true {
            let outcome = await Task.detached(priority: .userInitiated) {
                try? api.fetchAsset(file: file, destinationPath: destination)
            }.value
            switch outcome {
            case .fetched?:
                await MainActor.run { arrivals.generation &+= 1 }
                return .fetched
            case .onItsWay?:
                guard let delay = delays.popFirst() else { return .stillDownloading }
                try? await Task.sleep(for: delay)
                if Task.isCancelled { return .stillDownloading }
            case .notAVault?:
                return .notAVault
            case .missing?, nil:
                return .missing
            }
        }
    }

    /// Any cellular network (`isExpensive`), a personal hotspot, or Low
    /// Data Mode (`isConstrained`): a row then waits for a tap before
    /// downloading its file. Until the system has said which network this
    /// is, it waits for it a moment, then counts the network as limited:
    /// a heavy file never leaves unasked on a network not yet known.
    public static func networkIsLimited() async -> Bool {
        network.start()
        for _ in 0..<20 {
            if let limited = network.isLimited { return limited }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return network.isLimited ?? true
    }

    private static let network = NetworkWatch()

    private final class NetworkWatch: Sendable {
        private let monitor = NWPathMonitor()
        /// `nil` until the monitor's first answer.
        private let limited = OSAllocatedUnfairLock<Bool?>(initialState: nil)
        private let started = OSAllocatedUnfairLock(initialState: false)

        func start() {
            let first = started.withLock { started in
                defer { started = true }
                return !started
            }
            guard first else { return }
            let limited = self.limited
            monitor.pathUpdateHandler = { path in
                limited.withLock { $0 = path.isConstrained || path.isExpensive }
            }
            monitor.start(queue: DispatchQueue(label: "com.gloiiire.pinkha.vault-assets.network"))
        }

        var isLimited: Bool? { limited.withLock { $0 } }
    }

    /// The waits between two passes while iCloud downloads: about ten
    /// minutes in all, then nothing until the app comes back. Offline, the
    /// rows say what they wait for instead of spinning forever.
    static let retryDelays: [Duration] = [5, 10, 20, 40, 80, 160, 320].map { .seconds($0) }

    /// Two files under one name in `_assets/`: both are kept, and it is
    /// worth knowing it happens. Counted only — never a name.
    private static func reportDifferent(_ count: UInt32) {
        Observability.captureAsEvent(message: "vault assets: \(count) file(s) differ from the vault's under the same name")
    }

    /// What the views follow. Read by `@Observable` tracking from any view,
    /// sheets included, without going through the environment.
    @MainActor public static let arrivals = Arrivals()

    @MainActor @Observable
    public final class Arrivals {
        /// Moves each time files reach the device: a view that showed one
        /// missing loads it again.
        public internal(set) var generation = 0
        /// Some files are still downloading from iCloud.
        public internal(set) var waiting = false
    }
}
