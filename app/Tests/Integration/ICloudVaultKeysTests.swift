import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// An iCloud vault through the real `CoordinatedVaultFiles`, the real
// coordination and the real FFI (`PinkhaApi.openVault`). The simulator has
// no iCloud account, so `FakeICloud` plays the daemon: it says which files
// are dataless, ghosts or in conflict, and counts the round trips — the
// cost that #481 removes. Counts, never milliseconds (#467).

/// The iCloud daemon, as far as the vault asks it. Files are named by
/// their last component: every name in these tests is unique.
private final class FakeICloud: ICloudStatusSource, @unchecked Sendable {
    // `@unchecked`: every mutable property is guarded by `lock`.
    private let lock = NSLock()
    private var ghosts: Set<String> = []
    private var conflicts: Set<String> = []
    private var asked = 0

    func status(at url: URL) throws -> ICloudStatus {
        lock.withLock {
            asked += 1
            let name = url.lastPathComponent
            return ICloudStatus(
                download: ghosts.contains(name) ? .notDownloaded : .local,
                hasConflicts: conflicts.contains(name))
        }
    }

    func isDataless(at url: URL) -> Bool {
        lock.withLock { ghosts.contains(url.lastPathComponent) }
    }

    /// The file's bytes leave the device: dataless, under its real name.
    func evict(_ name: String) { lock.withLock { _ = ghosts.insert(name) } }

    func setConflict(_ name: String, _ on: Bool) {
        lock.withLock { if on { conflicts.insert(name) } else { conflicts.remove(name) } }
    }

    /// Round trips since the last call.
    func takeAsked() -> Int {
        lock.withLock { defer { asked = 0 }; return asked }
    }
}

private struct ICloudVault {
    let base: URL
    let iCloud = FakeICloud()
    var root: URL { base.appendingPathComponent("Vault", isDirectory: true) }

    init(leaves: Int) throws {
        base = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-icloud-\(UUID().uuidString)", isDirectory: true)
        for dir in [root, base.appendingPathComponent("Cache"), base.appendingPathComponent("Snapshots")] {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        for index in 0..<leaves {
            try write("Shelf\(index % 3)/Leaf\(index).md", "# Leaf \(index)\n\nText.\n")
        }
    }

    func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    func makeFiles() -> CoordinatedVaultFiles {
        CoordinatedVaultFiles(root: root, iCloud: iCloud, inICloud: true)
    }

    func openApi(_ files: CoordinatedVaultFiles) throws -> PinkhaApi {
        try PinkhaApi.openVault(
            files: files, indexPath: base.appendingPathComponent("index.db").path,
            cacheDir: base.appendingPathComponent("Cache").path)
    }

    var snapshots: String { base.appendingPathComponent("Snapshots").path }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@Suite("iCloud vault — keys asked only where the answer may change", .serialized)
struct ICloudVaultKeysTests {

    /// The guard: once the vault is open, neither a refresh nor a snapshot
    /// of an unchanged vault without ghosts asks iCloud anything — for 3
    /// leaves as for 60. Before #481, each asked every entry.
    @Test(arguments: [3, 60])
    func anUnchangedVaultIsNotAskedAgain(leaves: Int) throws {
        let vault = try ICloudVault(leaves: leaves); defer { vault.cleanUp() }
        let files = vault.makeFiles()

        _ = try files.walk(dir: "")
        #expect(vault.iCloud.takeAsked() == leaves)  // a cold walk asks each file once, no folder
        #expect(files.lastWalkReport.get().asked == leaves)
        _ = try files.walk(dir: "")
        #expect(vault.iCloud.takeAsked() == 0)
        #expect(files.lastWalkReport.get().entries == leaves + 3)

        let api = try vault.openApi(files)
        _ = vault.iCloud.takeAsked()
        _ = try api.refreshVault(paths: nil)
        #expect(vault.iCloud.takeAsked() == 0)
        _ = try api.snapshotVault(dir: vault.snapshots, keep: 7)
        #expect(vault.iCloud.takeAsked() == 0)
    }

    @Test func aChangedFileIsAskedAgainAndOnlyIt() throws {
        let vault = try ICloudVault(leaves: 6); defer { vault.cleanUp() }
        let files = vault.makeFiles()
        _ = try files.walk(dir: "")
        _ = vault.iCloud.takeAsked()
        try vault.write("Shelf0/Leaf0.md", "# Leaf 0\n\nA longer text than before.\n")
        _ = try files.walk(dir: "")
        #expect(vault.iCloud.takeAsked() == 1)
    }

    /// Invariant § 3.2: a ghost is not a deletion. A dataless file — the
    /// form iCloud Drive gives on iOS since 16.4 (TN3150) — is asked on
    /// every walk, reported not downloaded, never read, and its leaf stays
    /// listed, greyed out.
    @Test func aDatalessFileIsAGhostNeverADeletion() throws {
        let vault = try ICloudVault(leaves: 0); defer { vault.cleanUp() }
        try vault.write("Here.md", "# Here\n")
        try vault.write("Away.md", "# Away\n")
        vault.iCloud.evict("Away.md")
        let files = vault.makeFiles()

        for _ in 0..<2 {
            let walked = try files.walk(dir: "")
            #expect(walked.first { $0.path == "Away.md" }?.stat.download == .notDownloaded)
            #expect(walked.first { $0.path == "Here.md" }?.stat.download == .local)
        }
        #expect(files.lastWalkReport.get().notDownloaded == 1)
        #expect(files.lastWalkReport.get().disagreements == 0)
        let reads = try files.readMany(paths: ["Here.md", "Away.md"])
        #expect(reads[0].contents == Data("# Here\n".utf8))
        #expect(reads[1].failure == .NotDownloaded(path: "Away.md"))

        let api = try vault.openApi(files)
        let leaves = try api.listLeaves()
        #expect(leaves.count == 2)
        let away = try #require(leaves.first { $0.titlePlain == "Away" })
        #expect(try api.vaultUnavailableLeaves() == [away.id])
        // Still there after a refresh that reuses everything it can.
        _ = try api.refreshVault(paths: nil)
        #expect(try api.listLeaves().count == 2)
        #expect(try api.vaultUnavailableLeaves() == [away.id])
    }

    /// A file evicted after the walk remembered it: the dataless flag makes
    /// the next walk ask again, and the leaf stays.
    @Test func aFileEvictedLaterIsSeenByTheNextWalk() throws {
        let vault = try ICloudVault(leaves: 0); defer { vault.cleanUp() }
        try vault.write("Note.md", "# Note\n")
        let files = vault.makeFiles()
        let api = try vault.openApi(files)
        #expect(try api.vaultUnavailableLeaves().isEmpty)
        vault.iCloud.evict("Note.md")
        _ = try api.refreshVault(paths: nil)
        #expect(try api.listLeaves().count == 1)
        #expect(try api.vaultUnavailableLeaves().count == 1)
    }

    /// The legacy placeholder is a ghost by its name: nothing asked.
    @Test func aLegacyPlaceholderCostsNoRoundTrip() throws {
        let vault = try ICloudVault(leaves: 0); defer { vault.cleanUp() }
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": "Old.md", "NSURLFileSizeKey": 12], format: .binary, options: 0)
        try plist.write(to: vault.root.appendingPathComponent(".Old.md.icloud"))
        let files = vault.makeFiles()
        let walked = try files.walk(dir: "")
        #expect(walked.map(\.path) == ["Old.md"])
        #expect(walked.first?.stat.download == .notDownloaded)
        #expect(vault.iCloud.takeAsked() == 0)
        #expect(files.lastWalkReport.get().placeholders == 1)
    }

    /// A conflict surfaces on opening, stays through refreshes that ask
    /// nothing, and goes once iCloud says it is resolved — seen by the
    /// sweep, or by a `stat` (what an opened leaf and `didGain` trigger).
    @Test func aConflictSurfacesAndSurvivesTheReuse() throws {
        let vault = try ICloudVault(leaves: 0); defer { vault.cleanUp() }
        try vault.write("Torn.md", "# Torn\n")
        try vault.write("Calm.md", "# Calm\n")
        vault.iCloud.setConflict("Torn.md", true)
        let files = vault.makeFiles()
        let api = try vault.openApi(files)
        let torn = try #require(try api.listLeaves().first { $0.titlePlain == "Torn" })
        let calm = try #require(try api.listLeaves().first { $0.titlePlain == "Calm" })
        #expect(try api.vaultConflictedLeaves() == [torn.id])

        _ = vault.iCloud.takeAsked()
        _ = try api.refreshVault(paths: nil)
        #expect(vault.iCloud.takeAsked() == 0)
        #expect(try api.vaultConflictedLeaves() == [torn.id])

        // Resolved elsewhere, the file unchanged: no walk can see it…
        vault.iCloud.setConflict("Torn.md", false)
        _ = try api.refreshVault(paths: nil)
        #expect(try api.vaultConflictedLeaves() == [torn.id])
        // …the sweep does, and its paths go to a refresh.
        let changed = files.sweepConflicts { false }
        #expect(changed == ["Torn.md"])
        _ = try api.refreshVault(paths: changed)
        #expect(try api.vaultConflictedLeaves().isEmpty)

        // A conflict version arriving while the file keeps its date: the
        // refresh of that one path — an opened leaf, or `didGain` — asks.
        vault.iCloud.setConflict("Calm.md", true)
        _ = try api.refreshVault(paths: ["Calm.md"])
        #expect(try api.vaultConflictedLeaves() == [calm.id])
        // And the next full walk keeps it, asking nothing.
        _ = vault.iCloud.takeAsked()
        _ = try api.refreshVault(paths: nil)
        #expect(vault.iCloud.takeAsked() == 0)
        #expect(try api.vaultConflictedLeaves() == [calm.id])
    }
}
