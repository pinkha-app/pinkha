import Testing
import PinkhaCore
import Sentry
@testable import Pinkha

// `Observability` is a thin wrapper around Sentry. We can't reach into the
// SDK's internal state from tests, but we can pin down its public contract:
// the wrapper must tolerate misconfiguration without crashing the host app.

@Suite("Observability wrapper")
struct ObservabilityTests {

    @Test("start() is safe to invoke when Sentry is not configured")
    func startIsSafeWithoutDsn() {
        // The test bundle has no SENTRY_DSN in Info.plist, so start() should
        // detect the missing key and silently no-op. The contract: no crash,
        // no exception, just a benign return.
        Observability.start()
    }

    @Test("capture(_:) tolerates calls before start()")
    func captureBeforeStartIsSafe() {
        // The wrapper leaves that capture is safe to call before start().
        // We rely on the SDK's own no-op behaviour when uninitialized — the
        // wrapper must not add a precondition that breaks this guarantee.
        struct DummyError: Error {}
        Observability.capture(DummyError())
    }

    @Test("capture(message:) tolerates calls before start()")
    func captureMessageBeforeStartIsSafe() {
        Observability.capture(message: "test message")
    }
}

// Issue #477: with `debug` on, sentry-cocoa 8.x deadlocks the app at launch
// (its load validator holds dyld's lock while the app-hang tracker suspends
// every thread and then waits on that lock). These pin the configuration
// that avoids it without giving up crash and hang reports.
@Suite("Sentry options")
struct SentryOptionsTests {

    private func configured() -> Options {
        let options = Options()
        Observability.configure(options, dsn: "https://public@example.invalid/1")
        return options
    }

    @Test("debug mode stays off, in every build")
    func debugModeIsOff() {
        #expect(configured().debug == false)
    }

    @Test("crashes, app hangs and watchdog terminations are still reported")
    func crashAndHangReportingStayOn() {
        let options = configured()
        #expect(options.enableCrashHandler)
        #expect(options.enableAppHangTracking)
        #expect(options.appHangTimeoutInterval == 2)
        #expect(options.enableWatchdogTerminationTracking)
    }
}
