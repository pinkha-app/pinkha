import CryptoKit
import Foundation
import PinkhaFFI

/// The one place where a Foundation error becomes a `VaultIoError`
/// (PHASE-2-VAULT-APP § 1.4). Rust relies on three of them: `AlreadyExists`
/// (a move never replaces), `Unsupported` (no trash: the item stays) and
/// `Cancelled` (retried).
public enum VaultIoErrorMapping {

    public static func map(_ error: Error, path: String) -> VaultIoError {
        if let vault = error as? VaultIoError { return vault }
        let ns = error as NSError
        if ns.domain == NSCocoaErrorDomain {
            switch CocoaError.Code(rawValue: ns.code) {
            case .fileNoSuchFile, .fileReadNoSuchFile:
                return .NotFound(path: path)
            case .fileWriteFileExists:
                return .AlreadyExists(path: path)
            case .fileReadNoPermission, .fileWriteNoPermission:
                return .PermissionDenied(path: path, detail: describe(ns))
            case .userCancelled:
                return .Cancelled(detail: describe(ns))
            case .featureUnsupported:
                return .Unsupported(detail: describe(ns))
            case .ubiquitousFileUnavailable:
                return .NotDownloaded(path: path)
            default:
                break
            }
        }
        if ns.domain == NSPOSIXErrorDomain, let mapped = map(errno: Int32(ns.code), path: path, detail: describe(ns)) {
            return mapped
        }
        return .Other(detail: describe(ns))
    }

    /// A failed system call (`rmdir`), by its `errno`.
    public static func map(errno code: Int32, path: String, detail: String? = nil) -> VaultIoError? {
        let detail = detail ?? String(cString: strerror(code))
        switch code {
        case ENOENT: return .NotFound(path: path)
        case EEXIST: return .AlreadyExists(path: path)
        case EACCES, EPERM: return .PermissionDenied(path: path, detail: detail)
        case ENOTEMPTY: return .Other(detail: "`\(path)` is not empty: \(detail)")
        default: return nil
        }
    }

    private static func describe(_ error: NSError) -> String {
        "\(error.localizedDescription) (\(error.domain) \(error.code))"
    }
}

/// What Rust compares to know a file changed: the lowercase hexadecimal
/// SHA-256 of its bytes (`Fingerprint::of` in `fs.rs`).
public enum VaultFingerprint {
    public static func of(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
}
