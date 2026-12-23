import Foundation
import Sentry

/// Thin wrapper around the Sentry SDK. Call `start()` once at app boot, then
/// use `capture(_:)` to record errors. The DSN is read from `Info.plist`
/// (`SENTRY_DSN` key, injected at build time from `app/Config/Secrets.xcconfig`).
public enum Observability {

    /// Boots Sentry. No-op when the DSN is missing or still set to the
    /// placeholder — e.g. on a fresh checkout without local secrets.
    ///
    /// Also a no-op when running under XCTest. The unit-test target is
    /// hosted by the app, so `Bundle.main` returns the app's Info.plist
    /// (with a real SENTRY_DSN). Without this guard, every test that
    /// throws an error through `tryCatch` / `Observability.capture` would
    /// reach sentry.io for real and pollute the production dashboard.
    public static func start() {
        guard !isRunningUnderXCTest else {
            #if DEBUG
            print("[Observability] Sentry disabled (running under XCTest).")
            #endif
            return
        }
        let raw = Bundle.main.object(forInfoDictionaryKey: "SENTRY_DSN") as? String ?? ""
        #if DEBUG
        // Surface what was actually loaded so a missing/malformed DSN is easy
        // to diagnose from the Xcode console.
        print("[Observability] SENTRY_DSN from Info.plist: \(raw.isEmpty ? "(empty)" : raw)")
        #endif
        guard !raw.isEmpty, !raw.contains("your-dsn-here") else {
            #if DEBUG
            print("[Observability] Sentry disabled (no DSN or placeholder).")
            #endif
            return
        }
        SentrySDK.start { options in configure(options, dsn: raw) }
        #if DEBUG
        print("[Observability] Sentry started.")
        #endif
    }

    /// The options `start()` hands to Sentry. Separate from `start()` so
    /// that the choices keeping the app alive are pinned by unit tests.
    public static func configure(_ options: Options, dsn: String) {
        options.dsn = dsn
        options.environment = isDebugBuild ? "debug" : "release"
        options.attachStacktrace = true
        // **Never on, not even in debug builds** (issue #477, 2026-12-16).
        //
        // In sentry-cocoa 8.x, `debug` switches on two things that deadlock
        // the app together at launch:
        //
        // - `LoadValidator.checkForDuplicatedSDK`, run on `io.sentry.default`
        //   for every loaded image, takes dyld's loaders lock again and again;
        // - the app-hang tracker, when it fires, suspends every thread and
        //   then symbolicates (`sentrycrashdl_dladdr`) — which needs that
        //   same lock.
        //
        // If the main thread stalls 2 s while the validator holds the lock,
        // the tracker suspends the holder and waits on the lock forever: a
        // blank screen at launch, for good. Reproduced in 8 of 20 first
        // launches after install on an iOS 27.2 simulator, Mac under heavy
        // load; all eight samples showed that exact pair of stacks. Under
        // XCUITest it happened on every launch: that is why the test runner
        // never saw the app go idle (3 failures of 3 before, 4 passes after). Upstream:
        // getsentry/sentry-cocoa#4056 and #5609, fixed only in 9.x (#6562).
        //
        // Release builds always had `debug` off, so they never deadlocked
        // this way; debug builds — the simulator, `run-on-device.sh`,
        // XCUITest — could. Crash and hang reports work the same without
        // it: `debug` only adds the SDK's own console logs.
        options.debug = false
        // **Off, so the app can sleep** (author's decision, 2026-12-10).
        //
        // Automatic performance tracing starts Sentry's frames tracker: a
        // `CADisplayLink` that wakes the main thread on EVERY frame, 60 to
        // 120 times a second, even when nothing on screen moves. Measured on
        // the home screen, idle: 0.6–0.9 % CPU forever with it, 0.0 %
        // without, and zero `SentryFramesTracker` wake-ups in a 10 s
        // `sample`. For a notes app left open on screen, that is battery
        // spent for nothing.
        //
        // Lost while off: app-start time, slow/frozen frames and automatic
        // screen transactions. Kept: crashes, app hangs, watchdog
        // terminations, errors — none of them uses the frames tracker
        // (app-hang tracking V1 runs on its own thread; V2 is off).
        //
        // To measure performance for a while, flip this to `true` in one
        // build, then back. Gated in sentry-cocoa 8.58 by
        // `SentryBaseIntegration` (kIntegrationOptionStartFramesTracker).
        options.enableAutoPerformanceTracing = Self.measurePerformance
        // 100% in dev for visibility, reduced in release to control volume.
        options.tracesSampleRate = isDebugBuild ? 1.0 : 0.2

        // Terminaisons SANS signal — la seule catégorie qui ne
        // produisait aucun événement.
        //
        // Un testeur a rapporté que l'app « se ferme » en collant du
        // contenu depuis ChatGPT. Sentry ne contenait rien : ni
        // exception, ni crash. Son build remonte pourtant bien (il
        // avait déjà envoyé un événement de performance), donc
        // l'absence d'événement est elle-même l'indice — un crash par
        // signal aurait été capturé. Restent deux causes qui n'en
        // produisent pas : le watchdog qui tue une app dont le thread
        // principal ne répond plus, et la pression mémoire.
        //
        // Les deux se détectent à la relance suivante, par
        // élimination : ni crash, ni mise en arrière-plan, ni
        // extinction propre. D'où l'importance de laisser l'app
        // redémarrer normalement après l'incident.
        options.enableWatchdogTerminationTracking = true

        // Un blocage du thread principal assez long pour être tué
        // commence par un blocage plus court. Le capturer donne la
        // pile AVANT la mort, ce que la terminaison seule ne donne
        // jamais. 2 s est le seuil par défaut du SDK ; on le rend
        // explicite pour qu'il ne dérive pas silencieusement.
        options.enableAppHangTracking = true
        options.appHangTimeoutInterval = 2

        // …but NOT URLSession span capture. Swizzling every request turns
        // the set of links a user pastes into their private notes into
        // Sentry span data: `EmbedRowView` fetches OpenGraph metadata for
        // each embedded URL automatically, so host + path of those links
        // would ship off-device. Query strings are sanitized by the SDK,
        // but host and path are the identifying part.
        //
        // Distributed tracing to notion-proxy is unaffected — the
        // `sentry-trace` header is injected independently of this flag.
        options.enableNetworkTracking = false
        options.enableCaptureFailedRequests = false

        // Scrub note-derived text before anything leaves the device.
        //
        // `tryCatch` forwards every `PinkhaError.Storage` here, and that
        // variant is built from `CoreError::Io` — whose `Display`
        // includes the full path, i.e. the container UUID *and the
        // user-selected import filename*. A file called
        // "Therapy notes 2026.textbundle" became a Sentry event title.
        options.beforeSend = { event in
            // `SentryMessage.formatted` is read-only, so rebuild it.
            if let formatted = event.message?.formatted {
                event.message = SentryMessage(formatted: redactPaths(formatted))
            }
            event.exceptions?.forEach { exception in
                exception.value = redactPaths(exception.value)
            }
            return event
        }
    }

    /// Replaces filesystem paths with a placeholder, keeping the error shape
    /// but dropping the container UUID and any user-chosen filename.
    static func redactPaths(_ text: String) -> String {
        guard text.contains("/") else { return text }
        // Any run of non-space characters containing a slash is treated as a
        // path. Coarse on purpose: over-redacting a diagnostic string is
        // cheap, leaking a note title is not.
        return text
            .split(separator: " ", omittingEmptySubsequences: false)
            .map { token in token.contains("/") ? "<path>" : String(token) }
            .joined(separator: " ")
    }

    /// Reports an error to Sentry. Safe to call before `start()`: the SDK
    /// silently no-ops when uninitialized.
    public static func capture(_ error: Error) {
        SentrySDK.capture(error: error)
    }

    /// Records a lightweight breadcrumb that will be attached to the next
    /// captured event. Use this for flow tracing ("step N happened") — it's
    /// cheap (~microseconds, no stacktrace, batched in-memory) and survives
    /// app hangs the same way crash reports do.
    ///
    /// Do NOT use `SentrySDK.capture(message:)` in hot paths: each call
    /// serializes a full Event with a ~30-frame stacktrace and ships it
    /// synchronously, which blocks the main thread for hundreds of
    /// milliseconds and can suspend awaiting Tasks.
    public static func capture(message: String) {
        let breadcrumb = Breadcrumb(level: .info, category: "app")
        breadcrumb.message = message
        SentrySDK.addBreadcrumb(breadcrumb)
    }

    /// Captures a message as a full Sentry event (with stacktrace). Heavy —
    /// only call once per investigation, e.g. at the failure site. For
    /// regular flow tracing, prefer `capture(message:)` which is now a
    /// breadcrumb.
    public static func captureAsEvent(message: String) {
        SentrySDK.capture(message: message)
    }

    private static var isDebugBuild: Bool {
        #if DEBUG
        return true
        #else
        return false
        #endif
    }

    /// `true` when the current process is running an XCTest bundle.
    /// XCTest sets this env var to the absolute path of the test config
    /// plist before launching the runner — present in both unit and UI
    /// test contexts.
    /// Sentry's automatic performance tracing — off by default because it
    /// keeps the app awake on every frame. See `start()`; turn on for a
    /// build when performance data is needed, then off again.
    static let measurePerformance = false

    private static var isRunningUnderXCTest: Bool {
        ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
    }
}
