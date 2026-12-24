import CoreGraphics
import CryptoKit
import Foundation
import ImageIO
import UniformTypeIdentifiers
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
            publisher: try Publisher(baseUrl: url, attest: attest, keychain: keychain, cleaner: LocationStrippingCleaner(), diagrams: nil),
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
        #expect(center.offersPublishing, "a page published elsewhere can still be removed")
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
        #expect(!center.offersPublishing, "no server: the menu entry is left out")
        await #expect(throws: PublishError.NotConfigured) {
            _ = try await center.publish(api: api, leafId: leafId)
        }
        let none = PublishCenter(publisher: nil, attestSupported: true)
        #expect(none.availability == .notConfigured)
        #expect(!none.offersPublishing)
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
        #expect(center.offersPublishing)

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
                              url: "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz", meta: ""),
            StoredPublication(pageId: "zzzzzzzzzzzzzzzzzzzzzzzzzz", leafId: "not-a-leaf",
                              token: "pkp_y", url: "https://x", meta: ""),
        ])
        let center = try center(url: unreachable, attest: FakeAttest(supported: false), keychain: keychain)
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }

        let publication = try #require(center.publication(for: leafId.uppercased()))
        #expect(publication.url == "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz")
        #expect(center.publications.count == 1, "an item Pinkha did not write is skipped")

        // Unpublishing needs no App Attest: it reaches for the server.
        await #expect(throws: PublishError.self) { try await center.unpublish(api: api, leafId: leafId) }
        #expect(center.publication(for: leafId) != nil, "a failed unpublish keeps the token")

        try center.forget(leafId: leafId)
        #expect(center.publication(for: leafId) == nil)
        #expect(try keychain.publications().count == 1)
    }

    @Test func unpublishingANeverPublishedLeafIsTyped() async throws {
        let center = try center(url: unreachable, attest: FakeAttest(supported: true), keychain: MemoryPublishKeychain())
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        await #expect(throws: PublishError.NotPublished) {
            try await center.unpublish(api: api, leafId: UUID().uuidString)
        }
    }

    @Test func theUITestSeedOnlyTouchesTheMemoryKeychain() throws {
        let keychain = MemoryPublishKeychain()
        let leafId = UUID().uuidString.lowercased()
        let seeded = PublishCenter(
            publisher: try Publisher(baseUrl: "", attest: FakeAttest(supported: false), keychain: keychain, cleaner: LocationStrippingCleaner(), diagrams: nil),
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

    // ── No location leaves the device ─────────────────────────────────────

    /// A small JPEG that says it was taken in Paris.
    private func jpegWithGPS() throws -> Data {
        let context = try #require(CGContext(
            data: nil, width: 8, height: 8, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ))
        context.setFillColor(CGColor(red: 0.2, green: 0.5, blue: 0.8, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
        let image = try #require(context.makeImage())
        let data = NSMutableData()
        let destination = try #require(
            CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil)
        )
        let gps: [CFString: Any] = [
            kCGImagePropertyGPSLatitude: 48.8566, kCGImagePropertyGPSLatitudeRef: "N",
            kCGImagePropertyGPSLongitude: 2.3522, kCGImagePropertyGPSLongitudeRef: "E",
        ]
        CGImageDestinationAddImage(destination, image, [kCGImagePropertyGPSDictionary: gps] as CFDictionary)
        #expect(CGImageDestinationFinalize(destination))
        return data as Data
    }

    private func hasGPS(_ data: Data) -> Bool {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        else { return false }
        return properties[kCGImagePropertyGPSDictionary] != nil
    }

    @Test func aPhotoWithGPSIsPublishedWithoutItNamedAfterTheCleanBytes() throws {
        let (api, db) = try makeApi()
        let images = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_publish_images_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: images, withIntermediateDirectories: true)
        defer {
            try? FileManager.default.removeItem(at: db)
            try? FileManager.default.removeItem(at: images)
        }
        let photo = try jpegWithGPS()
        #expect(hasGPS(photo), "the fixture must carry a location")
        try photo.write(to: images.appendingPathComponent("photo.jpg"))
        let leafId = try api.createLeaf(title: "Holiday")
        _ = try api.addBlock(
            leafId: leafId,
            blockContentJson: #"{"Image":{"file":"photo.jpg","caption":[],"width":"Full"}}"#
        )
        let publisher = try Publisher(
            baseUrl: unreachable, attest: FakeAttest(supported: true),
            keychain: MemoryPublishKeychain(), cleaner: LocationStrippingCleaner(), diagrams: nil
        )

        let preview = try publisher.previewPage(
            api: api, leafId: leafId, imagesDir: images.path, coversDir: images.path, language: "en"
        )

        let asset = try #require(preview.assets.first)
        #expect(!hasGPS(asset.data), "the published bytes carry no location")
        let digest = SHA256.hash(data: asset.data).map { String(format: "%02x", $0) }.joined()
        #expect(asset.name == "\(digest).jpg", "the name is the digest of the stripped bytes")
        #expect(asset.data != photo)
        #expect(preview.html.contains(asset.name))
    }

    @Test func theCleanerKeepsAPictureWithoutLocationByteForByte() throws {
        let photo = try jpegWithGPS()
        let stripped = try LocationStrippingCleaner().clean(data: photo, fileExtension: "jpg")
        #expect(!hasGPS(stripped.data))
        let again = try LocationStrippingCleaner().clean(data: stripped.data, fileExtension: "JPG")
        #expect(again.data == stripped.data)
        #expect(again.fileExtension == "jpg")
    }

    // ── Sub-pages, hollow reservations ────────────────────────────────────

    @Test func theSheetKnowsHowManySubPagesALeafHas() throws {
        let (api, db) = try makeApi()
        defer { try? FileManager.default.removeItem(at: db) }
        let parent = try api.createLeaf(title: "Trip")
        let child = try api.createLeaf(title: "Day one")
        let grandchild = try api.createLeaf(title: "Morning")
        _ = try api.addBlock(leafId: parent, blockContentJson: #"{"Leaf":{"id":"\#(child)"}}"#)
        _ = try api.addBlock(leafId: child, blockContentJson: #"{"Leaf":{"id":"\#(grandchild)"}}"#)
        let center = try center(url: unreachable, attest: FakeAttest(supported: true), keychain: MemoryPublishKeychain())

        #expect(center.subpageCount(api: api, leafId: parent) == 2)
        #expect(center.subpageCount(api: api, leafId: grandchild) == 0)
        #expect(center.publishedWithCount(leafId: parent) == 0)
    }

    @Test func aHollowReservationIsHiddenAndSweptInTheBackground() async throws {
        let leafId = UUID().uuidString.lowercased()
        let keychain = MemoryPublishKeychain(items: [
            StoredPublication(pageId: "abcdefghijklmnopqrstuvwxyz", leafId: leafId,
                              token: "pkp_" + String(repeating: "x", count: 43),
                              url: "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz",
                              meta: #"{"content":false,"reserved":1}"#),
        ])
        let center = try center(url: unreachable, attest: FakeAttest(supported: true), keychain: keychain)
        #expect(center.publication(for: leafId) == nil, "no content: not shown as published")

        center.sweepAbandonedReservations()
        await center.backgroundWorkFinished()
        // Nothing answers here: the reservation waits for the next launch.
        #expect(try keychain.publications().count == 1)
    }
}
