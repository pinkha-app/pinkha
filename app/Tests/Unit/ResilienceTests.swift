import Testing
import SwiftUI
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

@testable import Pinkha

@Suite("PinkhaError — user messages and recoverability")
struct PinkhaErrorUXTests {

    @Test func notFoundProducesFriendlyMessage() {
        let msg = PinkhaError.NotFound(id: "abc").userMessage
        #expect(msg.contains("could not be found") || msg.contains("deleted"))
    }

    @Test func invalidOperationIncludesDetail() {
        let msg = PinkhaError.InvalidOperation(detail: "UUID invalide").userMessage
        #expect(msg.contains("UUID invalide"))
    }

    @Test func storageMessageIncludesDetail() {
        // Detail is surfaced verbatim so import errors (path issues, etc.)
        // give the user something actionable.
        let msg = PinkhaError.Storage(detail: "textbundle root does not exist: /foo").userMessage
        #expect(msg.contains("textbundle root does not exist"))
    }

    @Test func storageMessageFallsBackWhenDetailIsEmpty() {
        let msg = PinkhaError.Storage(detail: "").userMessage
        #expect(msg.contains("try again") || msg.contains("Try again"))
    }

    @Test func onlyStorageAndDownloadsAreRecoverable() {
        #expect(PinkhaError.Storage(detail: "x").isRecoverable)
        #expect(PinkhaError.NotDownloaded(path: "Notes/Pain.md").isRecoverable)
        #expect(!PinkhaError.NotFound(id: "x").isRecoverable)
        #expect(!PinkhaError.InvalidOperation(detail: "x").isRecoverable)
        // Retrying a conflict would write the version that lost.
        #expect(!PinkhaError.Conflict(id: "x").isRecoverable)
    }

    @Test func vaultErrorsSayWhatHappened() {
        #expect(PinkhaError.Conflict(id: "x").userMessage.contains("changed elsewhere"))
        #expect(PinkhaError.NotDownloaded(path: "p").userMessage.contains("iCloud"))
    }
}

// `ActionRepeater` is `@MainActor`, so the whole suite runs on the main
// actor. Time only moves through `ManualRepeatClock.advance(by:)`: nothing
// here sleeps for real, so a loaded machine cannot change the outcome. The
// time limit is a safety net against a hang, not a timing assertion.
@MainActor
@Suite("ActionRepeater — repeat timer", .timeLimit(.minutes(1)))
struct ActionRepeaterTests {

    private let interval: Duration = .milliseconds(120)

    @Test func notActiveWhenJustCreated() {
        let r = ActionRepeater(clock: ManualRepeatClock())
        #expect(!r.active)
    }

    @Test func activeAfterStart() {
        let r = ActionRepeater(clock: ManualRepeatClock())
        r.start(interval: interval) { /* noop */ }
        #expect(r.active)
        r.stop()
        #expect(!r.active)
    }

    @Test func stopIsIdempotent() {
        let r = ActionRepeater(clock: ManualRepeatClock())
        #expect(r.stop() == nil)
        #expect(r.stop() == nil)
        #expect(!r.active)
    }

    @Test func startWhileActiveIsNoOp() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        r.start(interval: interval) { counter.increment(by: 100) }
        await clock.waitForSleeps(1)
        clock.advance(by: interval)
        await clock.waitForSleeps(2)
        #expect(counter.value == 1, "only the first closure runs")
        await r.stop()?.value
    }

    @Test func productionKeepsTheSameRepeatRate() async {
        let clock = ManualRepeatClock()
        let r = ActionRepeater(clock: clock)
        r.start { /* noop */ }
        await clock.waitForSleeps(1)
        #expect(clock.requested == [.milliseconds(120)])
        await r.stop()?.value
    }

    @Test func firstStepWaitsOneFullInterval() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        await clock.waitForSleeps(1)
        #expect(counter.value == 0, "nothing fires on press")

        #expect(clock.advance(by: interval - .milliseconds(1)) == 0)
        #expect(counter.value == 0, "nothing fires before the interval is up")

        #expect(clock.advance(by: .milliseconds(1)) == 1)
        await clock.waitForSleeps(2)
        #expect(counter.value == 1)
        await r.stop()?.value
    }

    @Test func firesOncePerInterval() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        await clock.waitForSleeps(1)
        for tick in 1...10 {
            clock.advance(by: interval)
            await clock.waitForSleeps(tick + 1)
            #expect(counter.value == tick)
        }
        #expect(clock.requested.allSatisfy { $0 == interval })
        await r.stop()?.value
    }

    @Test func stopsFiringOnRelease() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        await clock.waitForSleeps(1)
        clock.advance(by: interval)
        await clock.waitForSleeps(2)
        #expect(counter.value == 1)

        await r.stop()?.value
        #expect(!r.active)
        #expect(clock.pendingSleepers == 0, "release cancels the pending wait")
        #expect(clock.advance(by: interval * 10) == 0)
        #expect(counter.value == 1)
    }

    /// The wait has ended but the loop has not run yet (the test holds the
    /// main actor). A release in that gap must still prevent the step.
    @Test func doesNotFireWhenCancelledAfterTheWaitEnded() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        await clock.waitForSleeps(1)

        #expect(clock.advance(by: interval) == 1)
        let loop = r.stop()
        await loop?.value
        #expect(counter.value == 0)
    }

    @Test func canStartAgainAfterStop() async {
        let clock = ManualRepeatClock()
        let counter = Counter()
        let r = ActionRepeater(clock: clock)
        r.start(interval: interval) { counter.increment() }
        await clock.waitForSleeps(1)
        await r.stop()?.value

        r.start(interval: interval) { counter.increment(by: 10) }
        await clock.waitForSleeps(2)
        clock.advance(by: interval)
        await clock.waitForSleeps(3)
        #expect(counter.value == 10)
        await r.stop()?.value
    }
}

/// Minimal counter, touched only from the main actor.
@MainActor
private final class Counter {
    private(set) var value: Int = 0
    func increment(by amount: Int = 1) { value += amount }
}

/// A `RepeatClock` whose time only moves when the test calls `advance(by:)`.
///
/// `waitForSleeps(_:)` is what makes the tests deterministic without real
/// time: after a step, the repeater always calls `sleep` again, so waiting for
/// the n-th call is waiting for the (n-1)-th step to have run.
private final class ManualRepeatClock: RepeatClock, @unchecked Sendable {
    private struct Sleeper {
        let id: Int
        let deadline: Duration
        let wake: CheckedContinuation<Void, any Error>
    }

    // Everything below is guarded by `lock`: cancellation handlers run on
    // whichever thread cancels, not on the main actor.
    private let lock = NSLock()
    private var now: Duration = .zero
    private var nextID = 0
    private var sleepers: [Sleeper] = []
    private var durations: [Duration] = []
    private var sleepWaiters: [(count: Int, resume: CheckedContinuation<Void, Never>)] = []

    /// Every duration passed to `sleep`, in call order.
    var requested: [Duration] { lock.withLock { durations } }
    var pendingSleepers: Int { lock.withLock { sleepers.count } }

    func sleep(for duration: Duration) async throws {
        let id = lock.withLock { nextID += 1; return nextID }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (wake: CheckedContinuation<Void, any Error>) in
                lock.lock()
                // Checked under the lock so a cancel racing this
                // registration either sees the sleeper or is seen here.
                if Task.isCancelled {
                    lock.unlock()
                    wake.resume(throwing: CancellationError())
                    return
                }
                sleepers.append(Sleeper(id: id, deadline: now + duration, wake: wake))
                durations.append(duration)
                let ready = takeWaiters(upTo: durations.count)
                lock.unlock()
                ready.forEach { $0.resume() }
            }
        } onCancel: {
            let cancelled: Sleeper? = lock.withLock {
                guard let index = sleepers.firstIndex(where: { $0.id == id }) else { return nil }
                return sleepers.remove(at: index)
            }
            cancelled?.wake.resume(throwing: CancellationError())
        }
    }

    /// Moves time forward and wakes every sleeper whose deadline has passed.
    /// Returns how many were woken.
    @discardableResult
    func advance(by duration: Duration) -> Int {
        let due: [Sleeper] = lock.withLock {
            now += duration
            let due = sleepers.filter { $0.deadline <= now }
            sleepers.removeAll { $0.deadline <= now }
            return due
        }
        due.forEach { $0.wake.resume() }
        return due.count
    }

    /// Returns once `sleep` has been called at least `count` times.
    func waitForSleeps(_ count: Int) async {
        await withCheckedContinuation { (resume: CheckedContinuation<Void, Never>) in
            lock.lock()
            if durations.count >= count {
                lock.unlock()
                resume.resume()
                return
            }
            sleepWaiters.append((count, resume))
            lock.unlock()
        }
    }

    /// Must be called with `lock` held.
    private func takeWaiters(upTo calls: Int) -> [CheckedContinuation<Void, Never>] {
        let ready = sleepWaiters.filter { $0.count <= calls }.map(\.resume)
        sleepWaiters.removeAll { $0.count <= calls }
        return ready
    }
}

@Suite("tryCatch — error capture without propagation")
struct TryCatchTests {

    @Test func returnsValueOnSuccess() {
        var msg: String? = nil
        let result = tryCatch(into: &msg) { return 42 }
        #expect(result == 42)
        #expect(msg == nil)
    }

    @Test func capturesPinkhaErrorAsUserMessage() {
        var msg: String? = nil
        let result: Int? = tryCatch(into: &msg) {
            throw PinkhaError.NotFound(id: "abc")
        }
        #expect(result == nil)
        #expect(msg?.contains("could not be found") == true || msg?.contains("deleted") == true)
    }

    @Test func capturesGenericErrorAsLocalizedDescription() {
        struct Boom: Error, LocalizedError {
            var errorDescription: String? { "ça a explosé" }
        }
        var msg: String? = nil
        let result: Int? = tryCatch(into: &msg) { throw Boom() }
        #expect(result == nil)
        #expect(msg == "ça a explosé")
    }
}
