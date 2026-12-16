import Foundation
import Observation
import PinkhaFFI

/// Publishing leaves to the web, for the UI. Rust runs the flow
/// (`Publisher`); this type only picks the platform pieces, moves the
/// blocking calls off the main thread, and keeps what is published for the
/// views to read.
@Observable @MainActor
public final class PublishCenter {
    public enum Availability: Equatable, Sendable {
        case ready
        /// This build has no API address (`PINKHA_API_URL`).
        case notConfigured
        /// No App Attest on this device (the simulator): nothing can be
        /// published, but a page published elsewhere can still be removed.
        case attestUnavailable
    }

    public let availability: Availability
    /// Published leaves, by leaf id.
    public private(set) var publications: [String: PublicationFfi] = [:]

    @ObservationIgnored private let publisher: Publisher?
    @ObservationIgnored private let imagesDirectory: @Sendable () throws -> URL
    @ObservationIgnored private let coversDirectory: @Sendable () throws -> URL
    /// Set only for UI-test runs, whose tokens live in memory.
    @ObservationIgnored private let uiTestKeychain: MemoryPublishKeychain?

    public init(
        publisher: Publisher?,
        attestSupported: Bool,
        uiTestKeychain: MemoryPublishKeychain? = nil,
        imagesDirectory: @escaping @Sendable () throws -> URL = { try ImageStorage.directory() },
        coversDirectory: @escaping @Sendable () throws -> URL = { try CoverImageStorage.directory() }
    ) {
        self.publisher = publisher
        self.uiTestKeychain = uiTestKeychain
        self.imagesDirectory = imagesDirectory
        self.coversDirectory = coversDirectory
        if let publisher, publisher.isConfigured() {
            availability = attestSupported ? .ready : .attestUnavailable
        } else {
            availability = .notConfigured
        }
        refresh()
    }

    /// The app's center: real App Attest and Keychain, the address from
    /// `Info.plist`. UI-test runs keep their tokens in memory.
    public static func live(
        bundle: Bundle = .main,
        arguments: [String] = ProcessInfo.processInfo.arguments
    ) -> PublishCenter {
        let attest = DeviceAppAttest()
        let isUITest = arguments.contains("--ui-test-data") || arguments.contains("--ui-test-clean")
        let memory = isUITest ? MemoryPublishKeychain() : nil
        let keychain: PublishKeychain = memory ?? SystemPublishKeychain()
        let url = PublishConfiguration.apiURL(bundle: bundle, arguments: arguments)
        return PublishCenter(
            publisher: try? Publisher(
                baseUrl: url, attest: attest, keychain: keychain, cleaner: LocationStrippingCleaner()
            ),
            attestSupported: attest.isSupported(),
            uiTestKeychain: memory
        )
    }

    /// UI tests only (`--ui-test-published`): marks the leaf as published,
    /// so the published state can be seen without a server. A no-op
    /// outside UI-test runs: the real Keychain is never touched.
    public func seedUITestPublication(leafId: String) {
        guard let uiTestKeychain else { return }
        let pageId = "uitestpageaaaaaaaaaaaaaaaa"
        try? uiTestKeychain.savePublication(publication: StoredPublication(
            pageId: pageId,
            leafId: leafId,
            token: "pkp_" + String(repeating: "A", count: 43),
            url: "https://pages.pinkha.app/\(pageId)"
        ))
        refresh()
    }

    public func publication(for leafId: String) -> PublicationFfi? {
        publications[leafId.lowercased()]
    }

    /// Rereads the Keychain: another device may have published or removed
    /// a page since.
    public func refresh() {
        guard let publisher else { return }
        let all = (try? publisher.publications()) ?? []
        publications = Dictionary(all.map { ($0.leafId.lowercased(), $0) }, uniquingKeysWith: { a, _ in a })
    }

    /// Publishes the leaf, or updates its page.
    public func publish(api: PinkhaApi, leafId: String) async throws -> PublishOutcomeFfi {
        let publisher = try requirePublisher()
        let images = try imagesDirectory().path
        let covers = try coversDirectory().path
        // The page takes the device's language: its `lang` and its few own words.
        let language = Locale.preferredLanguages.first ?? "en"
        let outcome = try await Task.detached(priority: .userInitiated) {
            try publisher.publish(
                api: api, leafId: leafId, imagesDir: images, coversDir: covers, language: language
            )
        }.value
        refresh()
        return outcome
    }

    public func unpublish(leafId: String) async throws {
        let publisher = try requirePublisher()
        defer { refresh() }
        try await Task.detached(priority: .userInitiated) {
            try publisher.unpublish(leafId: leafId)
        }.value
    }

    /// Drops a token the server refused, so the next publish takes a new link.
    public func forget(leafId: String) throws {
        try requirePublisher().forgetPublication(leafId: leafId)
        refresh()
    }

    private func requirePublisher() throws -> Publisher {
        guard let publisher else { throw PublishError.NotConfigured }
        return publisher
    }
}

/// Where the publishing API lives. Not a secret: it ships in every binary.
public enum PublishConfiguration {
    public static let infoKey = "PINKHA_API_URL"

    /// `Info.plist`'s `PINKHA_API_URL`; in debug builds, `--publish-api-url
    /// <url>` replaces it (a local server for UI tests). Empty when unset
    /// or still the template's placeholder.
    public static func apiURL(bundle: Bundle, arguments: [String]) -> String {
        #if DEBUG
        if let flag = arguments.firstIndex(of: "--publish-api-url"), flag + 1 < arguments.count {
            return arguments[flag + 1]
        }
        #endif
        let value = (bundle.object(forInfoDictionaryKey: infoKey) as? String ?? "")
            .trimmingCharacters(in: .whitespaces)
        return normalized(value)
    }

    static func normalized(_ value: String) -> String {
        guard let url = URL(string: value), let scheme = url.scheme,
              ["https", "http"].contains(scheme), url.host() != nil,
              !value.contains("your-api-id") else { return "" }
        return value
    }
}

extension PublishError {
    /// What the sheet says, in the user's language.
    public var userMessage: String {
        switch self {
        case .NotConfigured:
            String(localized: "Publishing isn't available in this build.")
        case .AttestUnavailable:
            String(localized: "Publishing needs App Attest, which this device doesn't offer. The simulator never does.")
        case .ImageLocation:
            String(localized: "A picture in this leaf says where it was taken, and that could not be removed. Nothing was published.")
        case .Attest, .Keychain, .Render, .Protocol:
            String(localized: "Publishing failed. Try again later.")
        case .Network:
            String(localized: "The server can't be reached. Check your connection and try again.")
        case .Throttled:
            String(localized: "The server is busy. Try again in a few seconds.")
        case .PageTooLarge:
            String(localized: "This leaf is too large to publish: at most 100 images, 10 MB per image, 50 MB in all.")
        case .NotPublished:
            String(localized: "This leaf isn't published from this device.")
        case .Rejected(let code, _):
            code.userMessage
        }
    }

    /// The server lost or refused the token: offer a new link.
    public var offersNewLink: Bool {
        if case .Rejected(.tokenInvalid, _) = self { return true }
        if case .Rejected(.pageNotFound, _) = self { return true }
        return false
    }
}

extension PublishErrorCode {
    var userMessage: String {
        switch self {
        case .tokenInvalid:
            String(localized: "This device can no longer update this page. Publish it again under a new link.")
        case .pageNotFound:
            String(localized: "This page no longer exists. Publish it again under a new link.")
        case .tooLarge:
            String(localized: "This leaf is too large to publish: at most 100 images, 10 MB per image, 50 MB in all.")
        case .quotaExceeded:
            String(localized: "You've reached today's publishing limit. Try again tomorrow.")
        case .storageFull:
            String(localized: "Publishing is unavailable for now.")
        case .internal:
            String(localized: "The server had a problem. Try again later.")
        case .payloadInvalid, .attestRequired, .attestInvalid, .attestCounter, .attestKeyUnknown,
             .attestationInvalid, .challengeInvalid, .unsupportedType:
            String(localized: "Publishing failed. Try again later.")
        }
    }
}
