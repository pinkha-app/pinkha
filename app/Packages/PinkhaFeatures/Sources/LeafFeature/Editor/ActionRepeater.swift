import Foundation

// ── Repeat clock ──────────────────────────────────────────────────────────────
// The repeater used to call `Task.sleep` directly, so its tests had to sleep
// for real and count ticks against the wall clock — which a loaded CI runner
// broke twice in one week. The wait now goes through this seam: production
// keeps `Task.sleep`, tests move time by hand.

/// The time source `ActionRepeater` waits on between two steps.
protocol RepeatClock: Sendable {
    /// Suspends for `duration`. Throws `CancellationError` if the calling
    /// task is cancelled before the time is up.
    func sleep(for duration: Duration) async throws
}

/// Real time, on the continuous clock — what the repeater always used.
struct ContinuousRepeatClock: RepeatClock {
    func sleep(for duration: Duration) async throws {
        try await Task.sleep(for: duration)
    }
}

// ── Action repeater ───────────────────────────────────────────────────────────
// Key repeat for the navigation arrows. Task-based so the loop is cancellable
// and MainActor-isolated — no Timer, no Sendable friction on the captured VM
// method.

/// Fires a closure at a regular interval while a navigation key is held down.
@MainActor
public final class ActionRepeater {
    /// The first step comes one full interval after `start`, not immediately,
    /// so a tap shorter than that moves exactly once (through the tap itself).
    static let defaultInterval: Duration = .milliseconds(120)

    private let clock: any RepeatClock
    private var task: Task<Void, Never>?
    public var active: Bool { task != nil }

    init(clock: any RepeatClock = ContinuousRepeatClock()) {
        self.clock = clock
    }

    /// Starts repeating `step` every `interval`. A second call while active
    /// is a no-op.
    func start(interval: Duration = ActionRepeater.defaultInterval,
               _ step: @escaping @MainActor () -> Void) {
        guard task == nil else { return }
        let clock = self.clock
        task = Task { @MainActor in
            while !Task.isCancelled {
                try? await clock.sleep(for: interval)
                // A release can land after the wait ended but before this
                // task got the main actor back: it must still win.
                guard !Task.isCancelled else { break }
                step()
            }
        }
    }

    /// Cancels the repeat loop. Returns the cancelled loop so a caller that
    /// needs to know it has wound down (a test) can await it.
    @discardableResult
    func stop() -> Task<Void, Never>? {
        let cancelled = task
        cancelled?.cancel()
        task = nil
        return cancelled
    }
}
