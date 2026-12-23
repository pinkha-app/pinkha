import DeviceCheck
import Foundation
import Testing
import PinkhaFFI
@testable import PinkhaCore

@Suite("Publishing — configuration, messages, in-memory Keychain")
struct PublishingTests {

    // ── Configuration ─────────────────────────────────────────────────────

    @Test func anAddressIsKeptOnlyWhenItIsAWebURL() {
        #expect(PublishConfiguration.normalized("https://abc.execute-api.eu-west-3.amazonaws.com")
                == "https://abc.execute-api.eu-west-3.amazonaws.com")
        #expect(PublishConfiguration.normalized("http://127.0.0.1:8787") == "http://127.0.0.1:8787")
        #expect(PublishConfiguration.normalized("") == "")
        #expect(PublishConfiguration.normalized("$(PINKHA_API_URL)") == "")
        #expect(PublishConfiguration.normalized("ftp://example.com") == "")
        #expect(PublishConfiguration.normalized("https://your-api-id.execute-api.us-east-1.amazonaws.com") == "")
    }

    @Test func aDebugBuildTakesTheAddressFromALaunchArgument() {
        let url = PublishConfiguration.apiURL(
            bundle: .main,
            arguments: ["app", "--publish-api-url", "http://127.0.0.1:8787"]
        )
        #expect(url == "http://127.0.0.1:8787")
        let dangling = PublishConfiguration.apiURL(bundle: .main, arguments: ["app", "--publish-api-url"])
        #expect(dangling == PublishConfiguration.apiURL(bundle: .main, arguments: []))
    }

    // ── Messages ──────────────────────────────────────────────────────────

    @Test func everyErrorHasAMessage() {
        let errors: [PublishError] = [
            .NotConfigured, .AttestUnavailable, .Attest(detail: "a"), .Keychain(detail: "k"),
            .Network(detail: "n"), .Throttled, .PageTooLarge(detail: "p"), .NotPublished,
            .Render(detail: "r"), .ImageLocation(file: "p.jpg"), .Protocol(detail: "x"),
        ]
        let codes: [PublishErrorCode] = [
            .payloadInvalid, .attestRequired, .attestInvalid, .attestCounter, .attestKeyUnknown,
            .attestationInvalid, .challengeInvalid, .tokenInvalid, .pageNotFound, .tooLarge,
            .unsupportedType, .quotaExceeded, .storageFull, .internal,
        ]
        for error in errors + codes.map({ PublishError.Rejected(code: $0, detail: "") }) {
            #expect(!error.userMessage.isEmpty, "no message for \(error)")
        }
    }

    @Test func onlyALostTokenOrPageOffersANewLink() {
        #expect(PublishError.Rejected(code: .tokenInvalid, detail: "").offersNewLink)
        #expect(PublishError.Rejected(code: .pageNotFound, detail: "").offersNewLink)
        #expect(!PublishError.Rejected(code: .quotaExceeded, detail: "").offersNewLink)
        #expect(!PublishError.Network(detail: "").offersNewLink)
    }

    @Test func aQuotaIsNotTheSameMessageAsABusyServer() {
        #expect(PublishError.Rejected(code: .quotaExceeded, detail: "").userMessage
                != PublishError.Throttled.userMessage)
    }

    // ── App Attest errors ─────────────────────────────────────────────────

    @Test func appleErrorsKeepTheirMeaningForRust() {
        #expect(DeviceAppAttest.attestError(from: DCError(.featureUnsupported)) == .Unsupported)
        if case .InvalidKey = DeviceAppAttest.attestError(from: DCError(.invalidKey)) {} else {
            Issue.record("invalidKey must reach Rust as InvalidKey")
        }
        #expect(DeviceAppAttest.attestError(from: DCError(.serverUnavailable))
                == .Failed(detail: DeviceAppAttest.serverUnavailable))
        if case .Failed = DeviceAppAttest.attestError(from: URLError(.notConnectedToInternet)) {} else {
            Issue.record("a foreign error is a failure")
        }
    }

    // ── In-memory Keychain ────────────────────────────────────────────────

    @Test func theMemoryKeychainReplacesByPageAndForgets() throws {
        let keychain = MemoryPublishKeychain()
        #expect(try keychain.attestKeyId() == nil)
        try keychain.setAttestKeyId(keyId: "a2V5")
        #expect(try keychain.attestKeyId() == "a2V5")

        let first = StoredPublication(pageId: "p", leafId: "l", token: "t1", url: "u1", meta: "")
        try keychain.savePublication(publication: first)
        try keychain.savePublication(publication: StoredPublication(pageId: "p", leafId: "l", token: "t2", url: "u2", meta: ""))
        #expect(try keychain.publications().map(\.token) == ["t2"])
        try keychain.removePublication(pageId: "p")
        try keychain.removePublication(pageId: "p")
        #expect(try keychain.publications().isEmpty)
        try keychain.setAttestKeyId(keyId: nil)
        #expect(try keychain.attestKeyId() == nil)
    }
}
