import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// `CoordinatedVaultFiles` against a real temporary folder, with the real
// `NSFileCoordinator`, and through the real FFI (`PinkhaApi.openVault`).
// The simulator has no iCloud: a placeholder is played by the legacy
// `.X.icloud` file the host normalises, and the trash answers
// `featureUnsupported` (TrashProbeTests).

/// A folder that stands for a vault, its index and its cache outside it.
private struct VaultFixture {
    let base: URL
    var root: URL { base.appendingPathComponent("Vault", isDirectory: true) }
    var index: URL { base.appendingPathComponent("Index/index.db") }
    var cache: URL { base.appendingPathComponent("Cache", isDirectory: true) }

    init() throws {
        base = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-vault-\(UUID().uuidString)", isDirectory: true)
        for dir in [root, index.deletingLastPathComponent(), cache] {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
    }

    func url(_ path: String) -> URL { root.appendingPathComponent(path) }

    func write(_ path: String, _ text: String) throws {
        let url = url(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    func text(_ path: String) throws -> String {
        String(decoding: try Data(contentsOf: url(path)), as: UTF8.self)
    }

    /// The vault's Markdown files, by vault path.
    func markdownFiles() -> [String] {
        let enumerator = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)
        var out: [String] = []
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "md", !url.path.contains("/.trash/") else { continue }
            out.append(String(url.standardizedFileURL.path.dropFirst(root.standardizedFileURL.path.count + 1)))
        }
        return out.sorted()
    }

    /// A placeholder as iCloud leaves it: `.Name.icloud`, a property list.
    func placeholder(_ path: String, size: Int = 321) throws {
        let name = VaultPaths.name(of: path)
        let stub = url(VaultPaths.join(VaultPaths.parent(of: path), VaultPlaceholder.placeholderName(for: name)))
        try FileManager.default.createDirectory(at: stub.deletingLastPathComponent(), withIntermediateDirectories: true)
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": name, "NSURLFileSizeKey": size], format: .binary, options: 0)
        try plist.write(to: stub)
    }

    /// `device` names another index beside the first: another device
    /// opening the same vault.
    func openApi(presenter: NSFilePresenter? = nil, device: String = "index") throws -> PinkhaApi {
        let index = index.deletingLastPathComponent().appendingPathComponent("\(device).db")
        return try PinkhaApi.openVault(
            files: CoordinatedVaultFiles(root: root, presenter: presenter),
            indexPath: index.path, cacheDir: cache.appendingPathComponent(device).path)
    }

    /// A device's own folders of covers and pictures, outside the vault.
    func deviceFolders(_ device: String) throws -> (covers: URL, images: URL) {
        let covers = base.appendingPathComponent("\(device)/Covers", isDirectory: true)
        let images = base.appendingPathComponent("\(device)/Images", isDirectory: true)
        for dir in [covers, images] {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        return (covers, images)
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

/// Another process, as far as coordination goes: a presenter on the vault
/// root that records what it is told.
private final class RecordingPresenter: NSObject, NSFilePresenter, @unchecked Sendable {
    let presentedItemURL: URL?
    let presentedItemOperationQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        return queue
    }()
    private let lock = NSLock()
    private var changed: [URL] = []

    init(root: URL) { presentedItemURL = root }

    func presentedSubitemDidChange(at url: URL) {
        lock.withLock { changed.append(url) }
    }

    var changes: [URL] { lock.withLock { changed } }

    func waitForChange(timeout: TimeInterval = 5) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if !changes.isEmpty { return true }
            Thread.sleep(forTimeInterval: 0.05)
        }
        return !changes.isEmpty
    }
}

@Suite("CoordinatedVaultFiles — the host's side of the port", .serialized)
struct CoordinatedVaultFilesTests {

    @Test func writeThenReadGivesTheBytesBack() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        let bytes = Data("# Hello\n\nCafé ☕\n".utf8)
        try files.writeAtomic(path: "Shelf/Deep/Note.md", contents: bytes, expectedFingerprint: nil)
        #expect(try files.read(path: "Shelf/Deep/Note.md") == bytes)
        // Replacing an existing file goes through `replaceItemAt`.
        let next = Data("second".utf8)
        try files.writeAtomic(path: "Shelf/Deep/Note.md", contents: next, expectedFingerprint: nil)
        #expect(try files.read(path: "Shelf/Deep/Note.md") == next)
    }

    @Test func aWriteExpectingOtherBytesChangesNothing() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write("Note.md", "theirs")
        #expect(throws: VaultIoError.Changed(path: "Note.md")) {
            try files.writeAtomic(path: "Note.md", contents: Data("mine".utf8),
                                  expectedFingerprint: VaultFingerprint.of(Data("what I read".utf8)))
        }
        #expect(try vault.text("Note.md") == "theirs")
        // The right fingerprint lets the write through.
        try files.writeAtomic(path: "Note.md", contents: Data("mine".utf8),
                              expectedFingerprint: VaultFingerprint.of(Data("theirs".utf8)))
        #expect(try vault.text("Note.md") == "mine")
    }

    @Test func aWriteExpectingAFileThatIsGoneIsChanged() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        #expect(throws: VaultIoError.Changed(path: "Gone.md")) {
            try files.writeAtomic(path: "Gone.md", contents: Data("x".utf8),
                                  expectedFingerprint: VaultFingerprint.of(Data("x".utf8)))
        }
        #expect(!FileManager.default.fileExists(atPath: vault.url("Gone.md").path))
    }

    @Test func walkAndListSeeHiddenFoldersAndRelativePaths() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write("A.md", "a")
        try vault.write("Shelf/.pinkha.yaml", "id: x")
        try vault.write("Shelf/B.md", "bb")
        try vault.write(".trash/C.md", "ccc")

        let walked = try files.walk(dir: "")
        #expect(walked.map(\.path) == [".trash", ".trash/C.md", "A.md", "Shelf", "Shelf/.pinkha.yaml", "Shelf/B.md"])
        let b = try #require(walked.first { $0.path == "Shelf/B.md" })
        #expect(b.stat.kind == .file)
        #expect(b.stat.size == 2)
        #expect(b.stat.download == .notUbiquitous)
        #expect(b.stat.modifiedMs != nil)
        #expect(walked.first { $0.path == "Shelf" }?.stat.kind == .dir)
        #expect(walked.first { $0.path == "Shelf" }?.stat.size == nil)

        #expect(try files.list(dir: "").map(\.path) == [".trash", "A.md", "Shelf"])
        #expect(try files.list(dir: "Shelf").map(\.path) == ["Shelf/.pinkha.yaml", "Shelf/B.md"])
        #expect(try files.walk(dir: "Shelf").map(\.path) == ["Shelf/.pinkha.yaml", "Shelf/B.md"])
    }

    @Test func statSaysWhatIsThere() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write("Shelf/Note.md", "12345")
        #expect(try files.stat(path: "Shelf/Note.md")?.size == 5)
        #expect(try files.stat(path: "Shelf")?.kind == .dir)
        #expect(try files.stat(path: "Missing.md") == nil)
        #expect(throws: VaultIoError.NotFound(path: "Missing.md")) { try files.read(path: "Missing.md") }
    }

    /// A vault outside iCloud is never asked for its files' iCloud keys —
    /// a call to the iCloud daemon each, 3.5 s for 2,525 entries (§ 7.3) —
    /// and reads as it always did: every entry « not ubiquitous ».
    @Test func aVaultOutsideICloudIsNotAskedForICloudKeys() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        try vault.write("Shelf/Note.md", "12345")
        let files = CoordinatedVaultFiles(root: vault.root)
        #expect(!files.inICloud)
        let walked = try files.walk(dir: "")
        #expect(walked.map(\.path) == ["Shelf", "Shelf/Note.md"])
        #expect(walked.allSatisfy { $0.stat.download == .notUbiquitous && !$0.stat.hasConflicts })
        #expect(try files.stat(path: "Shelf/Note.md")?.download == .notUbiquitous)
        #expect(try files.readMany(paths: ["Shelf/Note.md"]).first?.contents == Data("12345".utf8))
    }

    @Test func readManyFailsFileByFile() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write("A.md", "a")
        try vault.write("B.md", "b")
        try vault.placeholder("Ghost.md")
        let reads = try files.readMany(paths: ["A.md", "Missing.md", "B.md", "Ghost.md"])
        #expect(reads.map(\.path) == ["A.md", "Missing.md", "B.md", "Ghost.md"])
        #expect(reads[0].contents == Data("a".utf8))
        #expect(reads[1].failure == .NotFound(path: "Missing.md"))
        #expect(reads[2].contents == Data("b".utf8))
        #expect(reads[3].failure == .NotDownloaded(path: "Ghost.md"))
    }

    /// The guard of #482: a `readMany` makes one coordination per batch of
    /// `readBatchSize` files — 3 for 600 —, never one per file, and gives
    /// back every path in order. A batch with nothing to read (a missing
    /// file, a ghost) asks no coordination at all.
    @Test func readManyCoordinatesOncePerBatch() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let paths = (0..<600).map { "Shelf\($0 % 7)/Note\($0).md" }
        for (index, path) in paths.enumerated() { try vault.write(path, "note \(index)") }
        let files = CoordinatedVaultFiles(root: vault.root)
        #expect(CoordinatedVaultFiles.readBatchSize == 250)

        let reads = try files.readMany(paths: paths)
        #expect(reads.map(\.path) == paths)
        #expect(reads.enumerated().allSatisfy { $1.contents == Data("note \($0)".utf8) })
        #expect(files.readCoordinations.get() == ReadCoordinations(batches: 3, singles: 0))

        try vault.placeholder("Ghost.md")
        _ = try files.readMany(paths: ["Ghost.md", "Missing.md"])
        #expect(files.readCoordinations.get() == ReadCoordinations(batches: 3, singles: 0))
    }

    /// A grant that fails — on a device, a file that cannot be downloaded —
    /// would fail every file of its batch: each is then read under its own
    /// coordination, and keeps its own outcome.
    @Test func aFailedGrantFallsBackToOneReadPerFile() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        try vault.write("A.md", "a")
        try vault.write("B.md", "b")
        let files = CoordinatedVaultFiles(
            root: vault.root, presenter: nil, iCloud: SystemICloudStatusSource(), inICloud: false,
            grant: { _, _, queue, accessor in
                queue.addOperation { accessor(NSError(domain: NSCocoaErrorDomain, code: CocoaError.ubiquitousFileUnavailable.rawValue)) }
            })
        let reads = try files.readMany(paths: ["A.md", "Missing.md", "B.md"])
        #expect(reads.map(\.contents) == [Data("a".utf8), nil, Data("b".utf8)])
        #expect(reads[1].failure == .NotFound(path: "Missing.md"))
        #expect(files.readCoordinations.get() == ReadCoordinations(batches: 1, singles: 2))
    }

    /// A cancelled grant — a suspended app — cancels each file of the batch:
    /// the snapshot is abandoned, the refresh retries (§ 6.3). Nothing is
    /// read behind the system's back.
    @Test func aCancelledGrantCancelsEveryFileOfTheBatch() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        try vault.write("A.md", "a")
        try vault.write("B.md", "b")
        let files = CoordinatedVaultFiles(
            root: vault.root, presenter: nil, iCloud: SystemICloudStatusSource(), inICloud: false,
            grant: { _, _, queue, accessor in
                queue.addOperation { accessor(NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError)) }
            })
        let reads = try files.readMany(paths: ["A.md", "B.md"])
        #expect(reads.map(\.path) == ["A.md", "B.md"])
        for read in reads {
            #expect(read.contents == nil)
            guard case .Cancelled = read.failure else {
                Issue.record("\(read.path): \(String(describing: read.failure))"); continue
            }
        }
        #expect(files.readCoordinations.get() == ReadCoordinations(batches: 1, singles: 0))
    }

    @Test func aPlaceholderIsReportedUnderItsRealNameAndNeverReadNorWritten() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.placeholder("Shelf/Ghost.md", size: 999)
        let stubPath = vault.url("Shelf/.Ghost.md.icloud").path
        let stubBefore = try Data(contentsOf: URL(fileURLWithPath: stubPath))

        let walked = try files.walk(dir: "")
        #expect(walked.map(\.path) == ["Shelf", "Shelf/Ghost.md"])
        let ghost = try #require(walked.last)
        #expect(ghost.stat.download == .notDownloaded)
        #expect(ghost.stat.size == 999)
        #expect(try files.stat(path: "Shelf/Ghost.md")?.download == .notDownloaded)

        #expect(throws: VaultIoError.NotDownloaded(path: "Shelf/Ghost.md")) { try files.read(path: "Shelf/Ghost.md") }
        #expect(throws: VaultIoError.NotDownloaded(path: "Shelf/Ghost.md")) {
            try files.writeAtomic(path: "Shelf/Ghost.md", contents: Data("over".utf8), expectedFingerprint: nil)
        }
        #expect(throws: VaultIoError.NotDownloaded(path: "Shelf/Ghost.md")) {
            _ = try files.moveToTrash(path: "Shelf/Ghost.md")
        }
        // Nothing written beside it, nothing changed in it.
        #expect(!FileManager.default.fileExists(atPath: vault.url("Shelf/Ghost.md").path))
        #expect(try Data(contentsOf: URL(fileURLWithPath: stubPath)) == stubBefore)
        // And nothing moves onto it.
        try vault.write("Other.md", "o")
        #expect(throws: VaultIoError.AlreadyExists(path: "Shelf/Ghost.md")) {
            try files.rename(from: "Other.md", to: "Shelf/Ghost.md")
        }
    }

    @Test func renameNeverReplaces() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write("A.md", "a")
        try vault.write("B.md", "b")
        #expect(throws: VaultIoError.AlreadyExists(path: "B.md")) { try files.rename(from: "A.md", to: "B.md") }
        #expect(try vault.text("A.md") == "a")
        #expect(try vault.text("B.md") == "b")

        try files.rename(from: "A.md", to: "New/Folder/A.md")
        #expect(try vault.text("New/Folder/A.md") == "a")
        #expect(!FileManager.default.fileExists(atPath: vault.url("A.md").path))
        // Folders move whole.
        try files.rename(from: "New", to: "Moved")
        #expect(try vault.text("Moved/Folder/A.md") == "a")
        #expect(throws: VaultIoError.NotFound(path: "Nope.md")) { try files.rename(from: "Nope.md", to: "X.md") }
    }

    @Test func removeEmptyDirRemovesOnlyEmptyFolders() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try files.createDirAll(path: "Empty/Inner")
        try vault.write("Full/Note.md", "keep me")
        try vault.placeholder("HiddenGhost/Note.md")

        #expect(throws: VaultIoError.self) { try files.removeEmptyDir(path: "Full") }
        #expect(throws: VaultIoError.self) { try files.removeEmptyDir(path: "HiddenGhost") }
        #expect(throws: VaultIoError.self) { try files.removeEmptyDir(path: "Empty") }
        #expect(try vault.text("Full/Note.md") == "keep me")

        try files.removeEmptyDir(path: "Empty/Inner")
        try files.removeEmptyDir(path: "Empty")
        #expect(!FileManager.default.fileExists(atPath: vault.url("Empty").path))
        #expect(throws: VaultIoError.self) { try files.removeEmptyDir(path: "") }
    }

    @Test func theTrashLosesNothing() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try vault.write(".trash/Old.md", "old")
        do {
            let location = try files.moveToTrash(path: ".trash/Old.md")
            // A device with a trash: the item left the vault for it.
            #expect(!FileManager.default.fileExists(atPath: vault.url(".trash/Old.md").path))
            if let location { #expect(FileManager.default.fileExists(atPath: location)) }
        } catch let error as VaultIoError {
            // The simulator: no trash. The item must stay exactly where it was.
            guard case .Unsupported = error else { Issue.record("unexpected \(error)"); return }
            #expect(try vault.text(".trash/Old.md") == "old")
        }
        #expect(throws: VaultIoError.self) { _ = try files.moveToTrash(path: "") }
    }

    @Test func pathsOutsideTheVaultAreRefused() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let files = CoordinatedVaultFiles(root: vault.root)
        try Data("secret".utf8).write(to: vault.base.appendingPathComponent("outside.md"))
        #expect(throws: VaultIoError.self) { _ = try files.read(path: "../outside.md") }
        #expect(throws: VaultIoError.self) {
            try files.writeAtomic(path: "../outside.md", contents: Data("x".utf8), expectedFingerprint: nil)
        }
        #expect(String(decoding: try Data(contentsOf: vault.base.appendingPathComponent("outside.md")), as: UTF8.self) == "secret")
    }

    // MARK: Coordination is real

    /// Measured on 2026-12-16 (iOS 27.2 simulator): **both** presenters are
    /// told, our own included, and of the atomic write's temporary file
    /// (`Note.md.sb-…`) too — a file nobody coordinated. Those notices come
    /// from the system watching the folder, not from our coordinator, so
    /// `init(filePresenter:)` cannot silence them. S3's presenter therefore
    /// hears our own writes; it only marks paths dirty, and a refresh finds
    /// the bytes Pinkha wrote and reports nothing (R3).
    @Test func anotherPresenterIsToldOfOurWrites() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let other = RecordingPresenter(root: vault.root)
        let ours = RecordingPresenter(root: vault.root)
        NSFileCoordinator.addFilePresenter(other)
        NSFileCoordinator.addFilePresenter(ours)
        defer {
            NSFileCoordinator.removeFilePresenter(other)
            NSFileCoordinator.removeFilePresenter(ours)
        }
        let files = CoordinatedVaultFiles(root: vault.root, presenter: ours)
        try files.writeAtomic(path: "Note.md", contents: Data("hello".utf8), expectedFingerprint: nil)
        try files.writeAtomic(path: "Note.md", contents: Data("again".utf8), expectedFingerprint: nil)

        #expect(other.waitForChange(), "a presenter of another process must see a coordinated write")
        #expect(other.changes.contains { $0.lastPathComponent == "Note.md" })
        print("PRESENTER-SIM ours=\(ours.changes.map(\.lastPathComponent)) other=\(other.changes.map(\.lastPathComponent))")
    }

    // MARK: Through the FFI

    @Test func aVaultOpensThroughTheFfiAndWritesMarkdown() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        try vault.write("Existing.md", "# Existing\n\nAlready here.\n")
        let api = try vault.openApi()
        #expect(api.isVault())
        #expect(try api.listLeaves().map(\.titlePlain).contains("Existing"))

        let id = try api.createLeaf(title: "From Pinkha")
        #expect(vault.markdownFiles().contains("From Pinkha.md"))
        #expect(try api.listLeaves().contains { $0.id == id })
        // The index and the cache live outside the vault.
        #expect(FileManager.default.fileExists(atPath: vault.index.path))
        #expect(!vault.markdownFiles().contains { $0.hasSuffix(".db") })
        // Classic-only methods refuse.
        #expect(throws: PinkhaError.self) { _ = try api.libraryCensus() }
    }

    @Test func aChangeFromAnotherWriterSurfacesAsAConflictAndIsNeverOverwritten() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        let api = try vault.openApi()
        let id = try api.createLeaf(title: "Shared")
        _ = try api.getLeafJson(id: id)  // the editor holds this version

        // Obsidian, or iCloud bringing the iPad's version, writes the file
        // through its own coordinator.
        let path = try #require(vault.markdownFiles().first { $0.hasPrefix("Shared") })
        let theirs = try vault.text(path) + "\nWritten on the Mac.\n"
        var coordinationError: NSError?
        NSFileCoordinator(filePresenter: nil).coordinate(
            writingItemAt: vault.url(path), options: .forReplacing, error: &coordinationError
        ) { url in
            try? Data(theirs.utf8).write(to: url, options: .atomic)
        }
        #expect(coordinationError == nil)

        #expect(throws: PinkhaError.Conflict(id: id)) {
            try api.updateLeafTitle(id: id, newTitle: "Mine")
        }
        #expect(try vault.text(path) == theirs, "the other writer's version must survive untouched")

        // Reloading takes their version, and the next save goes through.
        let reloaded = try api.getLeafJson(id: id)
        #expect(reloaded.contains("Written on the Mac."))
        try api.updateLeafTitle(id: id, newTitle: "Mine")
        #expect(try api.listLeaves().first { $0.id == id }?.titlePlain == "Mine")
    }

    @Test func aPlaceholderLeafIsListedAndGreyedOutNeverLost() throws {
        let vault = try VaultFixture(); defer { vault.cleanUp() }
        try vault.write("Here.md", "# Here\n")
        try vault.placeholder("Away.md")
        let api = try vault.openApi()
        let leaves = try api.listLeaves()
        #expect(leaves.count == 2)
        let away = try #require(leaves.first { $0.titlePlain == "Away" })
        #expect(try api.vaultUnavailableLeaves() == [away.id])
        #expect(try api.vaultCensus().liveLeaves == 2)
        #expect(throws: PinkhaError.NotDownloaded(path: "Away.md")) { _ = try api.getLeafJson(id: away.id) }
    }

    // MARK: - Pictures follow the vault (#659)

    @Test func copyOutBringsAVaultFileToTheDeviceAndNeverReplacesOne() throws {
        let vault = try VaultFixture()
        defer { vault.cleanUp() }
        try vault.write("_assets/rose.png", "png bytes")
        let files = CoordinatedVaultFiles(root: vault.root)
        let destination = try vault.deviceFolders("phone").images.appendingPathComponent("rose.png")

        try files.copyOut(path: "_assets/rose.png", destination: destination.path)
        #expect(try Data(contentsOf: destination) == Data("png bytes".utf8))

        try vault.write("_assets/rose.png", "other bytes")
        #expect(throws: VaultIoError.AlreadyExists(path: "_assets/rose.png")) {
            try files.copyOut(path: "_assets/rose.png", destination: destination.path)
        }
        #expect(try Data(contentsOf: destination) == Data("png bytes".utf8), "the device's file is kept")
        let leftovers = try FileManager.default.contentsOfDirectory(atPath: destination.deletingLastPathComponent().path)
        #expect(leftovers == ["rose.png"], "no temporary file is left behind")
    }

    @Test func copyOutOfAPlaceholderAsksICloudAndWritesNothing() throws {
        let vault = try VaultFixture()
        defer { vault.cleanUp() }
        try vault.placeholder("_assets/far.png")
        let destination = try vault.deviceFolders("mac").images.appendingPathComponent("far.png")
        #expect(throws: VaultIoError.NotDownloaded(path: "_assets/far.png")) {
            try CoordinatedVaultFiles(root: vault.root)
                .copyOut(path: "_assets/far.png", destination: destination.path)
        }
        #expect(!FileManager.default.fileExists(atPath: destination.path))
    }

    @Test func aPictureSharedOnOneDeviceReachesTheOtherThroughTheFfi() throws {
        let vault = try VaultFixture()
        defer { vault.cleanUp() }
        let phone = try vault.openApi(device: "phone")
        let phoneFolders = try vault.deviceFolders("phone")
        let leafId = try phone.createLeaf(title: "Garden")
        let source = phoneFolders.images.appendingPathComponent("rose.png")
        try Data("png bytes of a rose".utf8).write(to: source)
        _ = try phone.addBlock(leafId: leafId, blockContentJson: #"{"Image":{"file":"rose.png"}}"#)
        #expect(try phone.shareAsset(name: "rose.png", sourcePath: source.path) == .written)
        #expect(try vault.text("_assets/rose.png") == "png bytes of a rose")

        let mac = try vault.openApi(device: "mac")
        let macFolders = try vault.deviceFolders("mac")
        let arrivals = try mac.fetchMissingAssets(coversDir: macFolders.covers.path, imagesDir: macFolders.images.path,
                                                  maxBytes: VaultAssets.largestBroughtUnseen)
        #expect(arrivals.fetched == 1)
        #expect(try Data(contentsOf: macFolders.images.appendingPathComponent("rose.png"))
                == Data("png bytes of a rose".utf8))
        let again = try mac.fetchMissingAssets(coversDir: macFolders.covers.path, imagesDir: macFolders.images.path,
                                                  maxBytes: VaultAssets.largestBroughtUnseen)
        #expect(again.fetched == 0, "what is there is not fetched again")
    }

    @Test func aVideoWaitsForItsRowInsteadOfComingWithThePictures() async throws {
        let vault = try VaultFixture()
        defer { vault.cleanUp() }
        let phone = try vault.openApi(device: "phone")
        let phoneFolders = try vault.deviceFolders("phone")
        let leafId = try phone.createLeaf(title: "Trip")
        let source = phoneFolders.images.appendingPathComponent("trip.mov")
        try Data("a video".utf8).write(to: source)
        _ = try phone.addBlock(leafId: leafId, blockContentJson: #"{"Video":{"file":"trip.mov"}}"#)
        #expect(try phone.shareAsset(name: "trip.mov", sourcePath: source.path) == .written)

        let mac = try vault.openApi(device: "mac")
        let macFolders = try vault.deviceFolders("mac")
        let pass = try mac.fetchMissingAssets(coversDir: macFolders.covers.path, imagesDir: macFolders.images.path,
                                              maxBytes: VaultAssets.largestBroughtUnseen)
        #expect(pass.deferred == 1 && pass.fetched == 0)
        let video = macFolders.images.appendingPathComponent("trip.mov")
        #expect(!FileManager.default.fileExists(atPath: video.path), "never downloaded unseen")
        // Its row shown: fetched on its own.
        #expect(try mac.fetchAsset(file: "trip.mov", destinationPath: video.path) == .fetched)
        #expect(try Data(contentsOf: video) == Data("a video".utf8))
    }

    @Test func theCatchUpSharesWhatNoSaveShared() throws {
        let vault = try VaultFixture()
        defer { vault.cleanUp() }
        let phone = try vault.openApi(device: "phone")
        let folders = try vault.deviceFolders("phone")
        let leafId = try phone.createLeaf(title: "Imported")
        try Data("cover".utf8).write(to: folders.covers.appendingPathComponent("sky.jpg"))
        try phone.updateLeafCover(id: leafId, cover: "sky.jpg")

        let report = try phone.catchUpAssets(coversDir: folders.covers.path, imagesDir: folders.images.path)
        #expect(report.copied == 1)
        #expect(try vault.text("_assets/sky.jpg") == "cover")
    }
}
