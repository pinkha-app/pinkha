import Foundation
import Testing
import PinkhaFFI
import PinkhaCore

/// Swift ↔ the real Rust `Publisher`, with a fake App Attest and the
/// in-memory Keychain. No server is reachable here: these check what the
/// app does before and around the network, and that Rust really calls the
/// Swift side.
@Suite("Publishing — Swift and the Rust flow")
@MainActor
struct PublishingIntegrationTests {

    /// Counts calls; signs by echoing the hash.
    final class FakeAttest: AppAttestProvider, @unchecked Sendable {
        let supported: Bool
        private let lock = NSLock()
        private var keys = 0

        init(supported: Bool) { self.supported = supported }

        var generatedKeys: Int { lock.withLock { keys } }

        func isSupported() -> Bool { supported }
        func generateKey() throws -> String {
            lock.withLock { keys += 1 }
            return Data("key-\(generatedKeys)".utf8).base64EncodedString()
        }
        func attestKey(keyId: String, clientDataHash: Data) throws -> Data { clientDataHash }
        func generateAssertion(keyId: String, clientDataHash: Data) throws -> Data { clientDataHash }
    }

    /// Nothing listens on the discard port: every call fails fast.
    private let unreachable = "http://127.0.0.1:9"

    private func makeApi() throws -> (PinkhaApi, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_publish_\(UUID().uuidString).db")
        return (try PinkhaApi(dbPath: db.path), db)
    }

    private func center(
        url: String, attest: FakeAttest, keychain: MemoryPublishKeychain
    ) throws -> PublishCenter {
        PublishCenter(
            publisher: try Publisher(baseUrl: url, attest: attest, keychain: keychain),
            attestSupported: attest.isSupported(),
            imagesDirectory: { FileManager.default.temporaryDirectory }
        )
    }

    @Test func theSimulatorCannotPublishAndSaysSoBeforeAnyRequest() async throws {
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        let leafId = try api.createLeaf(title: "Note")
        let attest = FakeAttest(supported: false)
        let center = try center(url: unreachable, attest: attest, keychain: MemoryPublishKeychain())

        #expect(center.availability == .attestUnavailable)
        await #expect(throws: PublishError.AttestUnavailable) {
            _ = try await center.publish(api: api, leafId: leafId)
        }
        #expect(attest.generatedKeys == 0)
    }

    @Test func aBuildWithoutAddressIsNotConfigured() async throws {
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        let leafId = try api.createLeaf(title: "Note")
        let center = try center(url: "", attest: FakeAttest(supported: true), keychain: MemoryPublishKeychain())

        #expect(center.availability == .notConfigured)
        await #expect(throws: PublishError.NotConfigured) {
            _ = try await center.publish(api: api, leafId: leafId)
        }
        let none = PublishCenter(publisher: nil, attestSupported: true)
        #expect(none.availability == .notConfigured)
        #expect(throws: PublishError.NotConfigured) { try none.forget(leafId: leafId) }
    }

    @Test func aFirstPublishRegistersAKeyThroughSwift() async throws {
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        let leafId = try api.createLeaf(title: "Note")
        let attest = FakeAttest(supported: true)
        let keychain = MemoryPublishKeychain()
        let center = try center(url: unreachable, attest: attest, keychain: keychain)
        #expect(center.availability == .ready)

        do {
            _ = try await center.publish(api: api, leafId: leafId)
            Issue.record("nothing listens: the publish must fail")
        } catch let error as PublishError {
            guard case .Network = error else {
                Issue.record("expected a network error, got \(error)")
                return
            }
        }
        // Rust asked Swift for a key before reaching for the challenge.
        #expect(attest.generatedKeys >= 1)
        #expect(try keychain.attestKeyId() == nil, "a key is kept only once registered")
        #expect(center.publication(for: leafId) == nil)
    }

    @Test func pagesPublishedElsewhereAreListedWithoutTheirToken() async throws {
        let leafId = UUID().uuidString.lowercased()
        let keychain = MemoryPublishKeychain(items: [
            StoredPublication(pageId: "abcdefghijklmnopqrstuvwxyz", leafId: leafId,
                              token: "pkp_" + String(repeating: "x", count: 43),
                              url: "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz"),
            StoredPublication(pageId: "zzzzzzzzzzzzzzzzzzzzzzzzzz", leafId: "not-a-leaf",
                              token: "pkp_y", url: "https://x"),
        ])
        let center = try center(url: unreachable, attest: FakeAttest(supported: false), keychain: keychain)

        let publication = try #require(center.publication(for: leafId.uppercased()))
        #expect(publication.url == "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz")
        #expect(center.publications.count == 1, "an item Pinkha did not write is skipped")

        // Unpublishing needs no App Attest: it reaches for the server.
        await #expect(throws: PublishError.self) { try await center.unpublish(leafId: leafId) }
        #expect(center.publication(for: leafId) != nil, "a failed unpublish keeps the token")

        try center.forget(leafId: leafId)
        #expect(center.publication(for: leafId) == nil)
        #expect(try keychain.publications().count == 1)
    }

    @Test func unpublishingANeverPublishedLeafIsTyped() async throws {
        let center = try center(url: unreachable, attest: FakeAttest(supported: true), keychain: MemoryPublishKeychain())
        await #expect(throws: PublishError.NotPublished) {
            try await center.unpublish(leafId: UUID().uuidString)
        }
    }

    @Test func theUITestSeedOnlyTouchesTheMemoryKeychain() throws {
        let keychain = MemoryPublishKeychain()
        let leafId = UUID().uuidString.lowercased()
        let seeded = PublishCenter(
            publisher: try Publisher(baseUrl: "", attest: FakeAttest(supported: false), keychain: keychain),
            attestSupported: false,
            uiTestKeychain: keychain
        )
        seeded.seedUITestPublication(leafId: leafId)
        #expect(seeded.publication(for: leafId) != nil)

        let other = MemoryPublishKeychain()
        let live = try center(url: "", attest: FakeAttest(supported: false), keychain: other)
        live.seedUITestPublication(leafId: leafId)
        #expect(live.publication(for: leafId) == nil)
    }
}
