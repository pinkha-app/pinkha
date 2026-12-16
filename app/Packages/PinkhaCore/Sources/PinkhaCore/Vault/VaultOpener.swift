import Foundation
import PinkhaFFI

/// Where the vault mode stands, for the interface.
public enum VaultStatus: Equatable, Sendable {
    /// The classic library: no vault involved.
    case classic
    /// Resolving the folder, then reading it into its index (first pass:
    /// about a second for 2,500 leaves on the Mac, § 7.2).
    case opening
    case open(VaultRecord)
    /// The vault could not be opened. The interface says so and offers to
    /// pick the folder again or go back to the classic library — never an
    /// empty vault in its place (§ 2.3).
    case unreachable(record: VaultRecord?, failure: VaultAccessFailure)
}

/// What opening a vault gave.
public enum VaultOpening: Sendable {
    case opened(api: PinkhaApi, access: VaultAccess, watcher: VaultWatcher)
    case unreachable(record: VaultRecord?, failure: VaultAccessFailure)
}

/// Opens a vault from its key: resolve the folder (bookmark or Pinkha's
/// own), open its access, put `CoordinatedVaultFiles` over it, and open
/// `PinkhaApi` on it, which catches the index up with the files (§ 6.2).
///
/// Blocking — bookmarks, iCloud, the first read of the vault — so always
/// called from `Task.detached`, never from the main thread.
public enum VaultOpener {

    public static func open(key: String, registry given: VaultRegistry? = nil) -> VaultOpening {
        let registry: VaultRegistry
        do {
            registry = try given ?? VaultRegistry.standard()
        } catch {
            return .unreachable(record: nil, failure: .openFailed(detail: error.localizedDescription))
        }
        let access: VaultAccess
        switch registry.open(key: key) {
        case .success(let opened): access = opened
        case .failure(let failure): return .unreachable(record: registry.record(key: key), failure: failure)
        }
        // The watcher's presenter goes to every coordinator of the vault
        // (`init(filePresenter:)`), so it exists before the files do (§ 1.5).
        let watcher = VaultWatcher(root: access.root, watchesContainer: access.record.kind == .pinkhaCloud)
        if access.record.kind == .pinkhaCloud {
            VaultWatcher.downloadAhead(root: access.root)
        }
        let files = CoordinatedVaultFiles(root: access.root, presenter: watcher.presenter)
        if files.inICloud {
            // The walks reuse iCloud's answers; the sweep catches what a
            // walk cannot see (§ 3.7).
            watcher.attachConflictSweep(files)
        }
        do {
            let api = try PinkhaApi.openVault(
                files: files,
                indexPath: try registry.indexPath(for: key),
                cacheDir: try registry.cacheDirectory(for: key))
            // Where its snapshots go, resolved now — far from the passage to
            // the background that needs it — but without holding up the
            // opening: iCloud can block (§ 7.3).
            let root = access.root
            Task.detached(priority: .utility) {
                LibrarySnapshots.prepareVaultDestination(key: key, vaultRoot: root)
            }
            return .opened(api: api, access: access, watcher: watcher)
        } catch {
            access.close()
            let detail = (error as? PinkhaError)?.userMessage ?? error.localizedDescription
            return .unreachable(record: access.record, failure: .openFailed(detail: detail))
        }
    }
}
