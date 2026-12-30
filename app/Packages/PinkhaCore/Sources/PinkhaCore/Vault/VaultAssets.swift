import Foundation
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
/// - **bring**: every file the library names that the device lacks is
///   copied out; those iCloud is still downloading are asked for again,
///   spaced out, for a few minutes, then at the next return to the app.
///
/// Nothing here ever deletes or replaces a file, on either side.
public enum VaultAssets {
    /// The vault library open now, if any: what a storage shares into.
    private static let library = OSAllocatedUnfairLock<PinkhaApi?>(initialState: nil)

    static func attach(_ api: PinkhaApi?) {
        library.withLock { $0 = api }
    }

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
        var report = Pass(catchUp: nil, arrivals: AssetArrivalsFfi(fetched: 0, onTheirWay: 0, missing: 0))
        if catchUp {
            let caught = try api.catchUpAssets(coversDir: covers, imagesDir: images)
            if caught.different > 0 { reportDifferent(caught.different) }
            report.catchUp = caught
        }
        report.arrivals = try api.fetchMissingAssets(coversDir: covers, imagesDir: images)
        return report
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
