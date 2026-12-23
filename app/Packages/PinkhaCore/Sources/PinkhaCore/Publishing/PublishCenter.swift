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
    /// Whether the UI should mention publishing at all. A build without a
    /// server address must not advertise a feature that cannot work.
    public var offersPublishing: Bool { availability != .notConfigured }
    /// Published leaves, by leaf id.
    public private(set) var publications: [String: PublicationFfi] = [:]

    @ObservationIgnored private let publisher: Publisher?
    @ObservationIgnored private let imagesDirectory: @Sendable () throws -> URL
    @ObservationIgnored private let coversDirectory: @Sendable () throws -> URL
    /// Background republishing and sweeps, chained one after the other.
    @ObservationIgnored private var backgroundWork: Task<Void, Never>?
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
    /// `Info.plist`. UI-test runs keep their tokens in memory. `diagrams`
    /// draws those of a page; without it, their source is published.
    public static func live(
        diagrams: DiagramDrawer? = nil,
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
                baseUrl: url, attest: attest, keychain: keychain, cleaner: LocationStrippingCleaner(), diagrams: diagrams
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
            url: "https://pages.pinkha.app/\(pageId)",
            meta: ""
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

    /// Publishes the leaf, or updates its page; with `withSubpages`, its
    /// whole sub-page tree, children first. Then, in the background, the
    /// published pages that cite any of them are republished.
    public func publish(
        api: PinkhaApi, leafId: String, withSubpages: Bool = false
    ) async throws -> PublishOutcomeFfi {
        let publisher = try requirePublisher()
        let folders = try folders()
        let before = Set(publications.keys)
        let outcome = try await Task.detached(priority: .userInitiated) {
            try publisher.publish(
                api: api, leafId: leafId, imagesDir: folders.images, coversDir: folders.covers,
                language: folders.language, withSubpages: withSubpages
            )
        }.value
        refresh()
        // Pages that just appeared: their citing pages gain a link.
        let appeared = Set(publications.keys).subtracting(before).union([leafId.lowercased()])
        republishCiting(api: api, changed: Array(appeared))
        return outcome
    }

    /// Takes the page down; with `withSubpages`, the sub-pages published
    /// with it too. Then the pages that cite them lose the mention.
    public func unpublish(api: PinkhaApi, leafId: String, withSubpages: Bool = false) async throws {
        let publisher = try requirePublisher()
        let before = Set(publications.keys)
        defer { refresh() }
        _ = try await Task.detached(priority: .userInitiated) {
            try publisher.unpublish(leafId: leafId, withSubpages: withSubpages)
        }.value
        refresh()
        let gone = before.subtracting(publications.keys).union([leafId.lowercased()])
        republishCiting(api: api, changed: Array(gone))
    }

    /// Sub-pages under the leaf, at any depth.
    public func subpageCount(api: PinkhaApi, leafId: String) -> UInt32 {
        (try? publisher?.subpageCount(api: api, leafId: leafId)) ?? 0
    }

    /// Sub-pages published together with the leaf.
    public func publishedWithCount(leafId: String) -> UInt32 {
        (try? publisher?.publishedWithCount(leafId: leafId)) ?? 0
    }

    /// Republishes, in the background and **one batch after the other**,
    /// the published pages that cite one of `changed`. Each batch waits for
    /// the previous one, so two quick changes never republish a page twice
    /// at the same time. Failures are left for the next change: a citing
    /// page is still a correct page, only its link is stale.
    public func republishCiting(api: PinkhaApi, changed: [String]) {
        guard let publisher, availability == .ready, !changed.isEmpty,
              let folders = try? folders() else { return }
        let previous = backgroundWork
        backgroundWork = Task.detached(priority: .utility) { [weak self] in
            await previous?.value
            _ = try? publisher.republishCiting(
                api: api, changed: changed, imagesDir: folders.images,
                coversDir: folders.covers, language: folders.language
            )
            await self?.refresh()
        }
    }

    /// Waits for the background republishing queued so far (tests).
    public func backgroundWorkFinished() async {
        await backgroundWork?.value
    }

    /// At launch: deletes the reservations an interrupted publish left
    /// without content — the server keeps them otherwise, each holding one
    /// of the key's live-page slots. In the background.
    public func sweepAbandonedReservations() {
        guard let publisher, availability != .notConfigured else { return }
        let previous = backgroundWork
        backgroundWork = Task.detached(priority: .utility) {
            await previous?.value
            _ = try? publisher.sweepAbandoned()
        }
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

    private struct Folders: Sendable {
        let images: String
        let covers: String
        /// The page takes the device's language: its `lang` and its few own words.
        let language: String
    }

    private func folders() throws -> Folders {
        Folders(
            images: try imagesDirectory().path,
            covers: try coversDirectory().path,
            language: Locale.preferredLanguages.first ?? "en"
        )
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
