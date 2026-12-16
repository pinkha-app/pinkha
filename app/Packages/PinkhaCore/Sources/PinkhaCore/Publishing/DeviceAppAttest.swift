import DeviceCheck
import Foundation
import PinkhaFFI

/// App Attest for publishing, called by Rust (`AppAttestProvider`) on the
/// thread that runs `Publisher.publish`, never the main one. Each call
/// waits for Apple's completion handler.
///
/// Apple, "Establishing your app's integrity": after `serverUnavailable`,
/// retry attestation later *with the same key and hash* rather than make a
/// new key. Done once here, after a short pause; any other failure lets
/// Rust discard the key and make a new one.
public final class DeviceAppAttest: AppAttestProvider, @unchecked Sendable {
    private let service = DCAppAttestService.shared
    private let retryPause: TimeInterval

    public init(retryPause: TimeInterval = 2) {
        self.retryPause = retryPause
    }

    public func isSupported() -> Bool {
        service.isSupported
    }

    public func generateKey() throws -> String {
        try Self.wait { done in self.service.generateKey(completionHandler: done) }
    }

    public func attestKey(keyId: String, clientDataHash: Data) throws -> Data {
        do {
            return try attestOnce(keyId: keyId, hash: clientDataHash)
        } catch AttestError.Failed(let detail) where detail == Self.serverUnavailable {
            Thread.sleep(forTimeInterval: retryPause)
            return try attestOnce(keyId: keyId, hash: clientDataHash)
        }
    }

    public func generateAssertion(keyId: String, clientDataHash: Data) throws -> Data {
        try Self.wait { done in
            self.service.generateAssertion(keyId, clientDataHash: clientDataHash, completionHandler: done)
        }
    }

    private func attestOnce(keyId: String, hash: Data) throws -> Data {
        try Self.wait { done in
            self.service.attestKey(keyId, clientDataHash: hash, completionHandler: done)
        }
    }

    static let serverUnavailable = "serverUnavailable"

    /// Blocks the calling (Rust) thread until Apple answers.
    private static func wait<T>(
        _ start: (@escaping @Sendable (T?, (any Error)?) -> Void) -> Void
    ) throws -> T {
        let semaphore = DispatchSemaphore(value: 0)
        let box = ResultBox<T>()
        start { value, error in
            box.set(value: value, error: error)
            semaphore.signal()
        }
        semaphore.wait()
        return try box.get()
    }

    /// What Rust needs to tell apart: no App Attest here, a key the
    /// platform lost, anything else.
    static func attestError(from error: any Error) -> AttestError {
        guard let dc = error as? DCError else {
            return .Failed(detail: error.localizedDescription)
        }
        switch dc.code {
        case .featureUnsupported: return .Unsupported
        case .invalidKey: return .InvalidKey(detail: dc.localizedDescription)
        case .serverUnavailable: return .Failed(detail: serverUnavailable)
        default: return .Failed(detail: dc.localizedDescription)
        }
    }
}

private final class ResultBox<T>: @unchecked Sendable {
    private var value: T?
    private var error: (any Error)?
    private let lock = NSLock()

    func set(value: T?, error: (any Error)?) {
        lock.withLock {
            self.value = value
            self.error = error
        }
    }

    func get() throws -> T {
        try lock.withLock {
            if let error { throw DeviceAppAttest.attestError(from: error) }
            guard let value else { throw AttestError.Failed(detail: "no result") }
            return value
        }
    }
}
