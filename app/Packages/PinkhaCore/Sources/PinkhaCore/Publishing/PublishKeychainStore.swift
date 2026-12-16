import Foundation
import PinkhaFFI
import Security

/// The Keychain side of publishing (PUBLISH-API § 3, § 4.1), called by Rust.
///
/// - The App Attest key id stays on **this device**
///   (`…AfterFirstUnlockThisDeviceOnly`): its private key lives in this
///   Secure Enclave and survives neither a restore nor a migration.
/// - Page tokens are **synchronized** (iCloud Keychain): service
///   `app.pinkha.pages`, account = page id, `kSecAttrGeneric` = leaf id,
///   comment = the page state Rust writes (has content, published with),
///   label = page URL. Any device of the account can then update or
///   unpublish what another published. A synchronized item cannot be
///   `…ThisDeviceOnly`, hence `AfterFirstUnlock`.
public final class SystemPublishKeychain: PublishKeychain, @unchecked Sendable {
    static let pagesService = "app.pinkha.pages"
    static let attestService = "app.pinkha.attest"
    static let attestAccount = "key-id"

    public init() {}

    public func attestKeyId() throws -> String? {
        var query = attestQuery
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        try Self.check(status, "read the App Attest key id")
        return (item as? Data).flatMap { String(data: $0, encoding: .utf8) }
    }

    public func setAttestKeyId(keyId: String?) throws {
        let deleted = SecItemDelete(attestQuery as CFDictionary)
        if deleted != errSecItemNotFound {
            try Self.check(deleted, "forget the App Attest key id")
        }
        guard let keyId else { return }
        var item = attestQuery
        item[kSecValueData as String] = Data(keyId.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        try Self.check(SecItemAdd(item as CFDictionary, nil), "keep the App Attest key id")
    }

    /// Attributes first, then each token by its account: a synchronizable
    /// query allows no other `kSecMatch…` than the limit.
    public func publications() throws -> [StoredPublication] {
        var query = pagesQuery
        query[kSecReturnAttributes as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        var items: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &items)
        if status == errSecItemNotFound { return [] }
        try Self.check(status, "list published pages")
        let rows = items as? [[String: Any]] ?? []
        return try rows.compactMap { attributes in
            guard let pageId = attributes[kSecAttrAccount as String] as? String,
                  let leaf = attributes[kSecAttrGeneric as String] as? Data,
                  let leafId = String(data: leaf, encoding: .utf8),
                  let token = try token(pageId: pageId) else { return nil }
            let url = attributes[kSecAttrLabel as String] as? String ?? ""
            // Rust's state of the page (content up, published with…), stored verbatim.
            let meta = attributes[kSecAttrComment as String] as? String ?? ""
            return StoredPublication(pageId: pageId, leafId: leafId, token: token, url: url, meta: meta)
        }
    }

    public func savePublication(publication: StoredPublication) throws {
        try removePublication(pageId: publication.pageId)
        var item = pagesQuery
        item[kSecAttrAccount as String] = publication.pageId
        item[kSecAttrGeneric as String] = Data(publication.leafId.utf8)
        item[kSecAttrLabel as String] = publication.url
        item[kSecAttrComment as String] = publication.meta
        item[kSecValueData as String] = Data(publication.token.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        try Self.check(SecItemAdd(item as CFDictionary, nil), "keep the page token")
    }

    public func removePublication(pageId: String) throws {
        var query = pagesQuery
        query[kSecAttrAccount as String] = pageId
        let status = SecItemDelete(query as CFDictionary)
        if status != errSecItemNotFound {
            try Self.check(status, "forget the page token")
        }
    }

    private func token(pageId: String) throws -> String? {
        var query = pagesQuery
        query[kSecAttrAccount as String] = pageId
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        try Self.check(status, "read a page token")
        return (item as? Data).flatMap { String(data: $0, encoding: .utf8) }
    }

    private var pagesQuery: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.pagesService,
            kSecAttrSynchronizable as String: true,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    private var attestQuery: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.attestService,
            kSecAttrAccount as String: Self.attestAccount,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    static func check(_ status: OSStatus, _ what: String) throws {
        guard status == errSecSuccess else {
            let reason = SecCopyErrorMessageString(status, nil) as String? ?? "OSStatus \(status)"
            throw KeychainError.Failed(detail: "could not \(what): \(reason)")
        }
    }
}

/// An in-memory Keychain: for tests and UI-test runs, which must never
/// write a token into the real (synchronized) Keychain.
public final class MemoryPublishKeychain: PublishKeychain, @unchecked Sendable {
    private let lock = NSLock()
    private var keyId: String?
    private var items: [StoredPublication]

    public init(keyId: String? = nil, items: [StoredPublication] = []) {
        self.keyId = keyId
        self.items = items
    }

    public func attestKeyId() throws -> String? {
        lock.withLock { keyId }
    }

    public func setAttestKeyId(keyId: String?) throws {
        lock.withLock { self.keyId = keyId }
    }

    public func publications() throws -> [StoredPublication] {
        lock.withLock { items }
    }

    public func savePublication(publication: StoredPublication) throws {
        lock.withLock {
            items.removeAll { $0.pageId == publication.pageId }
            items.append(publication)
        }
    }

    public func removePublication(pageId: String) throws {
        lock.withLock { items.removeAll { $0.pageId == pageId } }
    }
}
