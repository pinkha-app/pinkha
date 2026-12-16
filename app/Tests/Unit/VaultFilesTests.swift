import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The pure parts of `CoordinatedVaultFiles` (PHASE-2-VAULT-APP § 1.4,
// § 1.6, § 3.2): how a Foundation error becomes a `VaultIoError`, how a
// placeholder's name is read, and which paths stay inside the vault.

@Suite("Vault files — error mapping")
struct VaultIoErrorMappingTests {

    private func cocoa(_ code: CocoaError.Code) -> NSError {
        NSError(domain: NSCocoaErrorDomain, code: code.rawValue)
    }

    @Test func missingFilesAreNotFound() {
        #expect(VaultIoErrorMapping.map(cocoa(.fileNoSuchFile), path: "a.md") == .NotFound(path: "a.md"))
        #expect(VaultIoErrorMapping.map(cocoa(.fileReadNoSuchFile), path: "a.md") == .NotFound(path: "a.md"))
    }

    @Test func anExistingDestinationIsAlreadyExists() {
        // The store's « a move never replaces » rests on this one.
        #expect(VaultIoErrorMapping.map(cocoa(.fileWriteFileExists), path: "b.md") == .AlreadyExists(path: "b.md"))
    }

    @Test func permissionsAreKeptWithTheirPath() {
        for code in [CocoaError.Code.fileReadNoPermission, .fileWriteNoPermission] {
            guard case .PermissionDenied(let path, _) = VaultIoErrorMapping.map(cocoa(code), path: "c.md") else {
                Issue.record("\(code) should be PermissionDenied"); continue
            }
            #expect(path == "c.md")
        }
    }

    @Test func aCancelledCoordinationIsCancelled() {
        // Rust turns it into `Interrupted`, which it retries.
        guard case .Cancelled = VaultIoErrorMapping.map(cocoa(.userCancelled), path: "") else {
            Issue.record("userCancelled should be Cancelled"); return
        }
    }

    @Test func noTrashIsUnsupported() {
        // What the simulator answers to `trashItem` (TrashProbeTests).
        guard case .Unsupported = VaultIoErrorMapping.map(cocoa(.featureUnsupported), path: "d.md") else {
            Issue.record("featureUnsupported should be Unsupported"); return
        }
    }

    @Test func anUnavailableUbiquitousFileIsNotDownloaded() {
        #expect(VaultIoErrorMapping.map(cocoa(.ubiquitousFileUnavailable), path: "e.md") == .NotDownloaded(path: "e.md"))
    }

    @Test func posixErrorsAreMappedToo() {
        let enoent = NSError(domain: NSPOSIXErrorDomain, code: Int(ENOENT))
        #expect(VaultIoErrorMapping.map(enoent, path: "f") == .NotFound(path: "f"))
        let eexist = NSError(domain: NSPOSIXErrorDomain, code: Int(EEXIST))
        #expect(VaultIoErrorMapping.map(eexist, path: "f") == .AlreadyExists(path: "f"))
    }

    @Test func aNonEmptyFolderIsNeverReportedAsMissing() {
        guard case .Other(let detail) = VaultIoErrorMapping.map(errno: ENOTEMPTY, path: "Shelf") else {
            Issue.record("ENOTEMPTY should be Other"); return
        }
        #expect(detail.contains("not empty"))
    }

    @Test func anythingElseIsOtherWithItsDomainAndCode() {
        let error = NSError(domain: "SomeDomain", code: 42)
        guard case .Other(let detail) = VaultIoErrorMapping.map(error, path: "g") else {
            Issue.record("unknown errors should be Other"); return
        }
        #expect(detail.contains("SomeDomain"))
        #expect(detail.contains("42"))
    }

    @Test func aVaultIoErrorPassesThroughUnchanged() {
        #expect(VaultIoErrorMapping.map(VaultIoError.Changed(path: "h.md"), path: "other") == .Changed(path: "h.md"))
    }
}

@Suite("Vault files — placeholders")
struct VaultPlaceholderTests {

    @Test func aPlaceholderNameGivesTheRealName() {
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: ".Note.md.icloud") == "Note.md")
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: "..pinkha.yaml.icloud") == ".pinkha.yaml")
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: ".Books.base.icloud") == "Books.base")
    }

    @Test func otherNamesAreNotPlaceholders() {
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: "Note.md") == nil)
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: "Note.md.icloud") == nil)
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: ".icloud") == nil)
        #expect(VaultPlaceholder.realName(ofPlaceholderNamed: ".trash") == nil)
    }

    @Test func theNameRoundTrips() {
        for name in ["Note.md", ".pinkha.yaml", "Café ☕.md"] {
            #expect(VaultPlaceholder.realName(ofPlaceholderNamed: VaultPlaceholder.placeholderName(for: name)) == name)
        }
    }

    @Test func thePropertyListNamesTheFileAndItsSize() throws {
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": "Réunion.md", "NSURLFileSizeKey": 1234],
            format: .binary, options: 0)
        let described = VaultPlaceholder.describe(placeholderNamed: ".Reunion.md.icloud", plist: plist)
        #expect(described?.name == "Réunion.md")
        #expect(described?.size == 1234)
    }

    @Test func anUnreadableListFallsBackOnTheDeducedName() {
        let described = VaultPlaceholder.describe(placeholderNamed: ".Note.md.icloud", plist: Data("junk".utf8))
        #expect(described?.name == "Note.md")
        #expect(described?.size == nil)
    }

    @Test func aListNamingAPathIsNotBelieved() throws {
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": "../escape.md"], format: .xml, options: 0)
        #expect(VaultPlaceholder.describe(placeholderNamed: ".Note.md.icloud", plist: plist)?.name == "Note.md")
    }

    @Test func downloadStatesMapOneToOne() {
        #expect(VaultDownloadState.of(isUbiquitous: false, status: nil) == .notUbiquitous)
        #expect(VaultDownloadState.of(isUbiquitous: nil, status: .current) == .notUbiquitous)
        #expect(VaultDownloadState.of(isUbiquitous: true, status: .current) == .local)
        #expect(VaultDownloadState.of(isUbiquitous: true, status: .downloaded) == .stale)
        #expect(VaultDownloadState.of(isUbiquitous: true, status: .notDownloaded) == .notDownloaded)
    }
}

@Suite("Vault files — paths")
struct VaultPathsTests {

    private func makeRoot() throws -> URL {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-vault-paths-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    @Test func relativePathsResolveUnderTheRoot() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        #expect(VaultPaths.resolve("", under: root)?.path == root.path)
        #expect(VaultPaths.resolve("Shelf/Note.md", under: root)?.path == root.appendingPathComponent("Shelf/Note.md").path)
        #expect(VaultPaths.resolve("./Note.md", under: root)?.path == root.appendingPathComponent("Note.md").path)
        // A path that does not exist yet still resolves (a new leaf).
        #expect(VaultPaths.resolve("New/Deep/Leaf.md", under: root) != nil)
    }

    @Test func pathsThatLeaveTheVaultAreRefused() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        #expect(VaultPaths.resolve("../outside.md", under: root) == nil)
        #expect(VaultPaths.resolve("Shelf/../../outside.md", under: root) == nil)
        #expect(VaultPaths.resolve("/etc/hosts", under: root) == nil)
    }

    @Test func aSymbolicLinkOutOfTheVaultIsRefused() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        let outside = try makeRoot(); defer { try? FileManager.default.removeItem(at: outside) }
        try FileManager.default.createSymbolicLink(
            at: root.appendingPathComponent("escape"), withDestinationURL: outside)
        #expect(VaultPaths.resolve("escape/secret.md", under: root) == nil)
    }

    /// The batch resolver of `readMany` caches each folder's canonical form:
    /// it must answer exactly as `resolve` does, a link to a file outside
    /// the vault included.
    @Test func theBatchResolverAgreesWithResolve() throws {
        let root = try makeRoot(); defer { try? FileManager.default.removeItem(at: root) }
        let outside = try makeRoot(); defer { try? FileManager.default.removeItem(at: outside) }
        let fm = FileManager.default
        try fm.createDirectory(at: root.appendingPathComponent("Shelf"), withIntermediateDirectories: true)
        try Data("a".utf8).write(to: root.appendingPathComponent("Shelf/Note.md"))
        try Data("s".utf8).write(to: outside.appendingPathComponent("secret.md"))
        try fm.createSymbolicLink(at: root.appendingPathComponent("escape"), withDestinationURL: outside)
        try fm.createSymbolicLink(
            at: root.appendingPathComponent("Shelf/Link.md"),
            withDestinationURL: outside.appendingPathComponent("secret.md"))
        try fm.createSymbolicLink(
            at: root.appendingPathComponent("Shelf/Inside.md"),
            withDestinationURL: root.appendingPathComponent("Shelf/Note.md"))

        var resolver = VaultPaths.Resolver(root: root)
        let paths = ["", ".", "Shelf/Note.md", "Shelf/Link.md", "Shelf/Inside.md", "Shelf/New.md",
                     "New/Deep/Leaf.md", "escape/secret.md", "escape", "../x.md", "/etc/hosts",
                     "Shelf/Note.md"]
        for path in paths {
            #expect(resolver.resolve(path)?.path == VaultPaths.resolve(path, under: root)?.path, "\(path)")
        }
        #expect(resolver.resolve("Shelf/Link.md") == nil, "a link to a file outside")
        #expect(resolver.resolve("Shelf/Inside.md") != nil)
    }

    @Test func parentAndNameSplitTheLastComponent() {
        #expect(VaultPaths.parent(of: "a/b/c.md") == "a/b")
        #expect(VaultPaths.parent(of: "c.md") == "")
        #expect(VaultPaths.name(of: "a/b/c.md") == "c.md")
        #expect(VaultPaths.join("", "c.md") == "c.md")
        #expect(VaultPaths.join("a", "c.md") == "a/c.md")
    }

    @Test func theFingerprintIsRustsLowercaseHexSha256() {
        // `printf 'hello' | shasum -a 256`
        #expect(VaultFingerprint.of(Data("hello".utf8))
            == "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824")
    }
}

/// The helpers of `readMany`'s batches (#482): the refusal of a dataless
/// file, and the queue that runs at the caller's quality of service.
@Suite("Vault files — batch reads")
struct DatalessReadsTests {

    @Test func edeadlkIsTheRefusalOfADatalessFile() {
        let posix = NSError(domain: NSPOSIXErrorDomain, code: Int(EDEADLK))
        #expect(DatalessReads.isRefusal(posix))
        // What `Data(contentsOf:)` throws, measured on an evicted iCloud
        // Drive file: Cocoa 256 over POSIX 11.
        let wrapped = NSError(
            domain: NSCocoaErrorDomain, code: CocoaError.fileReadUnknown.rawValue,
            userInfo: [NSUnderlyingErrorKey: posix])
        #expect(DatalessReads.isRefusal(wrapped))
    }

    @Test func otherErrorsAreNotARefusal() {
        #expect(!DatalessReads.isRefusal(NSError(domain: NSPOSIXErrorDomain, code: Int(ENOENT))))
        #expect(!DatalessReads.isRefusal(NSError(domain: NSCocoaErrorDomain, code: CocoaError.fileReadNoSuchFile.rawValue)))
        #expect(!DatalessReads.isRefusal(NSError(
            domain: NSCocoaErrorDomain, code: CocoaError.fileReadUnknown.rawValue,
            userInfo: [NSUnderlyingErrorKey: NSError(domain: NSPOSIXErrorDomain, code: Int(EIO))])))
    }

    /// The thread's policy is off inside, and back as it was after — even
    /// when the body throws: the accessor's thread belongs to a pool.
    @Test func materialisationIsOffInsideAndRestoredAfter() {
        let before = DatalessReads.currentPolicy
        let inside = DatalessReads.withoutMaterializing { DatalessReads.currentPolicy }
        #expect(inside == IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        #expect(DatalessReads.currentPolicy == before)

        struct Boom: Error {}
        #expect(throws: Boom.self) { try DatalessReads.withoutMaterializing { throw Boom() } }
        #expect(DatalessReads.currentPolicy == before)
    }

    @Test(arguments: [QualityOfService.utility, .userInitiated, .background, .userInteractive])
    func theAccessorQueueRunsAtTheCallersQuality(_ quality: QualityOfService) {
        let seen = LockedValue(QualityOfService.default)
        let done = DispatchSemaphore(value: 0)
        let thread = Thread {
            seen.set(CoordinatedVaultFiles.qualityOfCallingThread())
            done.signal()
        }
        thread.qualityOfService = quality
        thread.start()
        done.wait()
        #expect(seen.get() == quality)
    }
}
