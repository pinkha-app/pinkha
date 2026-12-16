import Darwin
import Foundation

/// Reads that refuse a dataless file instead of waiting for its download
/// (TN3150, PHASE-2-VAULT-APP § 1.6 ter).
///
/// Opening a dataless file — a ghost under its real name — makes the kernel
/// materialise it: the read blocks until iCloud has sent the bytes. With the
/// thread's I/O policy `IOPOL_MATERIALIZE_DATALESS_FILES_OFF`, the same open
/// fails at once with `EDEADLK`, and the file stays dataless. Measured on
/// macOS 27.3: `Data(contentsOf:)` of an evicted iCloud Drive file throws in
/// under a millisecond, and `SF_DATALESS` is still set afterwards.
enum DatalessReads {

    /// Runs `body` with materialisation off on the calling thread, then puts
    /// the thread's policy back. If the policy cannot be set, `body` runs
    /// anyway: reads may then wait for a download, as every read did before.
    static func withoutMaterializing<T>(_ body: () throws -> T) rethrows -> T {
        let previous = getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
        let changed = previous >= 0
            && setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD,
                IOPOL_MATERIALIZE_DATALESS_FILES_OFF) == 0
        defer {
            // The thread belongs to a pool: it must leave as it came.
            if changed {
                _ = setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, previous)
            }
        }
        return try body()
    }

    /// The thread's current policy, for tests.
    static var currentPolicy: Int32 {
        getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
    }

    /// Whether `error` is the refusal of a dataless file: `EDEADLK`, bare or
    /// under Foundation's `NSUnderlyingErrorKey`.
    static func isRefusal(_ error: Error) -> Bool {
        let ns = error as NSError
        if ns.domain == NSPOSIXErrorDomain { return ns.code == Int(EDEADLK) }
        if let underlying = ns.userInfo[NSUnderlyingErrorKey] as? Error { return isRefusal(underlying) }
        return false
    }
}
