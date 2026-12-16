import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// When a walk of an iCloud vault may reuse what iCloud said, and when the
// conflict sweep runs (PHASE-2-VAULT-APP § 3.7). Pure logic: no iCloud, no
// file, no clock but an injected one.

private let local = ICloudStatus(download: .local, hasConflicts: false)
private let conflicted = ICloudStatus(download: .local, hasConflicts: true)
private let ghost = ICloudStatus(download: .notDownloaded, hasConflicts: false)

private func entry(_ status: ICloudStatus, modified: Int64? = 1_000, size: UInt64? = 10) -> ICloudStatusLedger.Entry {
    ICloudStatusLedger.Entry(modifiedMs: modified, size: size, status: status)
}

@Suite("iCloud keys — what a walk asks")
struct ICloudStatusPlanTests {

    @Test func anUnknownFileIsAsked() {
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: nil, modifiedMs: 1_000, size: 10) == .ask)
    }

    @Test func anUnchangedFileReusesItsAnswerConflictsIncluded() {
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: entry(local), modifiedMs: 1_000, size: 10)
            == .reuse(local))
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: entry(conflicted), modifiedMs: 1_000, size: 10)
            == .reuse(conflicted))
    }

    @Test func aNewDateOrSizeIsAskedAgain() {
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: entry(local), modifiedMs: 2_000, size: 10) == .ask)
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: entry(local), modifiedMs: 1_000, size: 11) == .ask)
    }

    /// The bytes may have gone since the last answer.
    @Test func aDatalessFileIsAlwaysAsked() {
        #expect(ICloudStatusLedger.plan(isDataless: true, remembered: entry(local), modifiedMs: 1_000, size: 10) == .ask)
    }

    /// The bytes may have come since: a download keeps date and size.
    @Test func aRememberedGhostIsAlwaysAsked() {
        #expect(ICloudStatusLedger.plan(isDataless: false, remembered: entry(ghost), modifiedMs: 1_000, size: 10) == .ask)
    }

    @Test func noDateNothingToCompare() {
        #expect(ICloudStatusLedger.plan(
            isDataless: false, remembered: entry(local, modified: nil), modifiedMs: nil, size: 10) == .ask)
    }
}

@Suite("iCloud keys — the ledger")
struct ICloudStatusLedgerTests {

    @Test func updateSaysWhetherTheAnswerChanged() {
        let ledger = ICloudStatusLedger()
        #expect(!ledger.update(path: "A.md", status: conflicted))  // unknown path
        ledger.record(path: "A.md", modifiedMs: 1_000, size: 10, status: local)
        #expect(!ledger.update(path: "A.md", status: local))
        #expect(ledger.update(path: "A.md", status: conflicted))
        // The date and size it was asked for stay: the next walk reuses it.
        #expect(ledger.plan(path: "A.md", isDataless: false, modifiedMs: 1_000, size: 10) == .reuse(conflicted))
    }

    @Test func keepOnlyForgetsWhatTheWalkDidNotMeetUnderItsFolder() {
        let ledger = ICloudStatusLedger()
        for path in ["A.md", "S/B.md", "S/C.md", "SS/D.md"] {
            ledger.record(path: path, modifiedMs: 1, size: 1, status: local)
        }
        ledger.keepOnly(["S/B.md"], under: "S")
        #expect(ledger.paths == ["A.md", "S/B.md", "SS/D.md"])
        ledger.keepOnly(["A.md"], under: "")
        #expect(ledger.paths == ["A.md"])
    }
}

/// A sweeper that answers what it is told, and counts its runs.
private final class FakeSweeper: ICloudConflictSweeping, @unchecked Sendable {
    private let lock = NSLock()
    private var runs = 0
    let changed: [String]
    var cancelAfterStart: (() -> Void)?

    init(changed: [String]) { self.changed = changed }

    func sweepConflicts(isCancelled: () -> Bool) -> [String] {
        lock.withLock { runs += 1 }
        cancelAfterStart?()
        return isCancelled() ? [] : changed
    }

    var runCount: Int { lock.withLock { runs } }
}

/// A clock the test moves.
private final class TestClock: @unchecked Sendable {
    private let lock = NSLock()
    private var current = Date(timeIntervalSinceReferenceDate: 0)
    var now: Date { lock.withLock { current } }
    func advance(_ seconds: TimeInterval) { lock.withLock { current += seconds } }
}

@Suite("iCloud keys — the conflict sweep", .serialized)
struct ConflictSweepTests {

    private func makeWatcher(clock: TestClock, changes: VaultChangeQueue = VaultChangeQueue()) -> VaultWatcher {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("sweep-\(UUID().uuidString)")
        // `runSweep` drops the work: the test calls `sweepConflictsIfDue` itself.
        return VaultWatcher(
            root: root, watchesContainer: false, changes: changes,
            sweepSchedule: ConflictSweepSchedule(interval: 600),
            now: { clock.now }, runSweep: { _ in })
    }

    @Test func theScheduleIsDueAfterItsInterval() {
        let schedule = ConflictSweepSchedule(interval: 600)
        let start = Date(timeIntervalSinceReferenceDate: 0)
        #expect(schedule.isDue(lastSweep: nil, now: start))
        #expect(!schedule.isDue(lastSweep: start, now: start + 599))
        #expect(schedule.isDue(lastSweep: start, now: start + 600))
    }

    /// The walk at opening asked every file: no sweep for one interval.
    @Test func noSweepRightAfterOpening() {
        let clock = TestClock()
        let watcher = makeWatcher(clock: clock); defer { watcher.pause() }
        let sweeper = FakeSweeper(changed: ["A.md"])
        watcher.attachConflictSweep(sweeper)
        watcher.resume()
        #expect(watcher.sweepConflictsIfDue() == nil)
        clock.advance(600)
        #expect(watcher.sweepConflictsIfDue() == ["A.md"])
        #expect(sweeper.runCount == 1)
        // And not again before the next interval.
        #expect(watcher.sweepConflictsIfDue() == nil)
    }

    @Test func noSweepWhileTheAppIsAway() {
        let clock = TestClock()
        let watcher = makeWatcher(clock: clock)
        let sweeper = FakeSweeper(changed: [])
        watcher.attachConflictSweep(sweeper)
        clock.advance(600)
        #expect(watcher.sweepConflictsIfDue() == nil)  // never resumed
        #expect(sweeper.runCount == 0)
    }

    /// Leaving the app stops the sweep; the next return tries again.
    @Test func aStoppedSweepIsRetriedAtTheNextReturn() {
        let clock = TestClock()
        let watcher = makeWatcher(clock: clock); defer { watcher.pause() }
        let sweeper = FakeSweeper(changed: ["A.md"])
        watcher.attachConflictSweep(sweeper)
        watcher.resume()
        clock.advance(600)
        sweeper.cancelAfterStart = { watcher.pause() }
        #expect(watcher.sweepConflictsIfDue() == nil)
        sweeper.cancelAfterStart = nil
        watcher.resume()
        #expect(watcher.sweepConflictsIfDue() == ["A.md"])
        #expect(sweeper.runCount == 2)
    }

    @Test func whatTheSweepFindsGoesToTheNextRefresh() {
        let clock = TestClock()
        let changes = VaultChangeQueue(delay: .seconds(3600))  // never fires: read with `take`
        let watcher = makeWatcher(clock: clock, changes: changes); defer { watcher.pause() }
        watcher.attachConflictSweep(FakeSweeper(changed: ["S/B.md", "A.md"]))
        watcher.resume()
        clock.advance(600)
        _ = watcher.sweepConflictsIfDue()
        #expect(changes.take() == .paths(["A.md", "S/B.md"]))
    }
}
