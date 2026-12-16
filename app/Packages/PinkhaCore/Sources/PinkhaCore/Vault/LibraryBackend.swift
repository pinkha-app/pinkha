import Foundation

/// Which library the app opens (PHASE-2-VAULT-APP § 6.1). The classic
/// SQLite library is the default, and stays untouched while a vault is
/// open: the vault mode is an opt-in trial until the migration (phase 3).
public enum LibraryBackend: Equatable, Hashable, Sendable {
    case classic
    /// A vault of Markdown files, by its key in `vaults.json`.
    case vault(key: String)

    /// How `UserDefaults` keeps it: `classic`, or `vault:<key>`.
    public var storageValue: String {
        switch self {
        case .classic: "classic"
        case .vault(let key): "vault:\(key)"
        }
    }

    /// Anything unreadable is the classic library: an unknown value must
    /// never land the user in an empty vault.
    public init(storageValue: String?) {
        guard let storageValue, storageValue.hasPrefix("vault:") else {
            self = .classic
            return
        }
        let key = String(storageValue.dropFirst("vault:".count))
        self = key.isEmpty ? .classic : .vault(key: key)
    }

    public var vaultKey: String? {
        if case .vault(let key) = self { return key }
        return nil
    }
}
