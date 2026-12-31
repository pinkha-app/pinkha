import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

/// Cross-cutting state for the "reader / focus" mode that hides every
/// interactive chrome element so the user can just read a leaf.
///
/// Owned at the app root and injected via `@Environment`. Views observe
/// `isActive` to know whether to render their toolbar / accessory / etc.
/// Toggling fires a soft haptic so the user knows the gesture (long-press
/// or eyeglasses tap) was registered even when the visual change is subtle.
@MainActor
@Observable
public final class ReaderMode {
    public private(set) var isActive: Bool = false

    /// Effective color scheme of the currently-open leaf when it
    /// overrides the global appearance via its Books-style theme.
    /// `nil` means "no leaf is forcing a scheme right now" — root tabs
    /// or a leaf in `.original` theme. Read by `ContentView` so it can
    /// apply `.preferredColorScheme` to the whole TabView (and thus
    /// the bottom accessory bar's icons, which sit in the parent's
    /// SwiftUI environment and otherwise miss the leaf's per-doc
    /// `.preferredColorScheme` override).
    ///
    /// Set from `LeafView.onAppear` / `onChange` / `onDisappear`.
    public var activeLeafColorScheme: ColorScheme? = nil

    /// The locked leaf that brought reader mode on by itself (« Full text
    /// when locked »), and how to unlock it; `nil` when the user asked for
    /// reader mode. What came by itself leaves by itself, with that leaf;
    /// what the user asked for stays until they say otherwise.
    private var automatic: (leafId: String, unlock: @MainActor () -> Void)?

    public var automaticLeafId: String? { automatic?.leafId }

    public init() {}

    // MARK: - The transition

    /// The one timing of full text. Every way in or out goes through
    /// `setActive`, so whatever reads `isActive` moves together: the system
    /// bars (`ReaderChromeFade`), the floating controls, the status bar.
    /// One spring for both ways, without overshoot: leaving is entering read
    /// backwards, and nothing bounces.
    public static let motion: Animation = .smooth(duration: 0.4)

    private func setActive(_ active: Bool) {
        withAnimation(Self.motion) { isActive = active }
    }

    /// The user asks for reader mode, or for its end, with a haptic cue.
    public func toggle() {
        guard !isActive else { return exit() }
        automatic = nil
        setActive(true)
        Haptic.soft()
    }

    /// The user turns reader mode off: the glasses button, the multi-finger
    /// press. When a lock had brought it on, the lock opens in the same
    /// gesture and the same transition: the two came together, they go
    /// together. The bars come back whether or not the leaf could be
    /// unlocked.
    public func exit() {
        guard isActive else { return }
        let unlock = automatic?.unlock
        automatic = nil
        // One change, not two: an unlock on its own reaches the bar first and
        // takes its animation away.
        withAnimation(Self.motion) {
            unlock?()
            isActive = false
        }
        Haptic.soft()
    }

    /// The leaf on screen was unlocked: nothing left to read in full text.
    public func leafUnlocked() {
        automatic = nil
        guard isActive else { return }
        setActive(false)
        Haptic.soft()
    }

    /// A locked leaf is on screen and asks for full text. Silent: the user
    /// did not touch anything, so there is nothing to confirm by touch.
    /// Reader mode the user turned on stays theirs.
    public func activateAutomatically(for leafId: String, unlock: @escaping @MainActor () -> Void) {
        guard !isActive || automatic != nil else { return }
        automatic = (leafId, unlock)
        setActive(true)
    }

    /// A locked leaf arrived where another had brought reader mode on — the
    /// next page of a book. It answers for it at once: turning reader mode
    /// off must unlock the leaf being read, never the one just left.
    public func lockedLeafArrived(_ leafId: String, unlock: @escaping @MainActor () -> Void) {
        guard automatic != nil else { return }
        automatic = (leafId, unlock)
    }

    /// `leafId` left the screen: gives back the chrome it had hidden, and
    /// leaves its lock alone. Does nothing when another leaf has taken over
    /// since — SwiftUI announces the leaf that arrives before the one that
    /// leaves.
    public func leafLeft(_ leafId: String) {
        guard automaticLeafId == leafId else { return }
        automatic = nil
        setActive(false)
    }

    /// An unlocked leaf arrived where a locked one had hidden the chrome.
    public func unlockedLeafArrived() {
        guard automatic != nil else { return }
        automatic = nil
        setActive(false)
    }
}

/// Best-effort "ambient light" proxy used by `ReaderAppearance.ambient`
/// ("Match Surroundings"). iOS doesn't expose the ambient-light sensor
/// to apps, so we threshold `UIScreen.main.brightness` instead — when
/// the user dims the display in a dark room, brightness drops, and
/// the reader switches to dark.
///
/// Not perfect (the user could explicitly crank brightness in a dark
/// room) but it tracks the same signal Apple uses for True Tone and
/// is the only public knob available. The threshold (0.4) was chosen
/// by checking Apple Books' behaviour on device : the dark variant
/// kicks in when the brightness slider sits below ~40 %.
@MainActor
@Observable
public final class AmbientLight {
    /// Current `UIScreen.brightness` (0…1). Updated by an observer of
    /// `UIScreen.brightnessDidChangeNotification` so SwiftUI views
    /// reading `isDark` re-render when the user drags the brightness
    /// slider or iOS auto-dims for low light.
    public private(set) var brightness: CGFloat

    /// Threshold below which `isDark` flips to true. Tunable per
    /// product if 0.4 turns out to be too aggressive in practice.
    public var darkThreshold: CGFloat = 0.4

    /// Resolved "should the reader use dark variant?" derived from
    /// `brightness`. Pure function of the brightness reading — no
    /// hysteresis, since SwiftUI animations already smooth visual
    /// transitions.
    public var isDark: Bool { brightness < darkThreshold }

    // `nonisolated(unsafe)` because `NotificationCenter` itself is
    // thread-safe and we only assign once at init / read once at
    // deinit. The actual brightness reads inside the observer hop
    // back to MainActor explicitly. Without this, `deinit` can't
    // touch a MainActor-isolated property to remove the observer.
    private nonisolated(unsafe) var observer: NSObjectProtocol?

    public init() {
        #if !canImport(UIKit)
        // No screen brightness to read on the Mac: never "dark surroundings".
        self.brightness = 1
        #else
        self.brightness = UIScreen.main.brightness
        observer = NotificationCenter.default.addObserver(
            forName: UIScreen.brightnessDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.brightness = UIScreen.main.brightness
            }
        }
        #endif
    }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }
}

#if canImport(UIKit)
public extension UITraitCollection {
    /// The device's actual `userInterfaceStyle` — read from the
    /// `UIScreen`'s trait collection, which reflects the iOS
    /// Settings → Display & Brightness appearance and IGNORES any
    /// `overrideUserInterfaceStyle` the app may have set on its
    /// windows (e.g. `AppSettings.appearance == .dark` while the
    /// device is in light mode).
    ///
    /// Use this when "match device" semantically means "follow the
    /// OS preference, not the app preference". Distinct from
    /// `UITraitCollection.current.userInterfaceStyle`, which returns
    /// the override-aware value (correct for window-scoped styling
    /// but wrong for the "Match Device" reader-appearance choice).
    @MainActor
    static var deviceUserInterfaceStyle: UIUserInterfaceStyle {
        let scene = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .first
        return scene?.screen.traitCollection.userInterfaceStyle ?? .unspecified
    }
}
#endif

#if canImport(UIKit)
// MARK: - Multi-finger long-press gesture bridge
//
// SwiftUI's `LongPressGesture` doesn't expose `numberOfTouchesRequired`,
// so multi-finger long-press has to go through a UIKit recogniser.
//
// **Why the recognizer lives on the UIWindow, not a SwiftUI overlay :**
// an `.overlay { UIView }` UIView intercepts hit-testing for every
// underlying SwiftUI view — buttons, scrolls, taps all stop working
// because UIKit asks the overlay (on top) first and the overlay claims
// the touch. `cancelsTouchesInView = false` only matters once the
// recogniser is processing ; it doesn't redirect the initial hit-test.
//
// Window-level recognizers, on the other hand, see every touch in the
// app *without* participating in hit-testing — they sit alongside the
// view-tree dispatch, not on top of it. That's the textbook UIKit
// pattern for app-wide shortcuts.

public extension View {
    /// Triggers `perform` when the user holds `fingerCount` fingers down
    /// for ~0.5s anywhere on the screen. No-op when `enabled == false`.
    /// Installed at the UIWindow level so it never interferes with the
    /// hit-testing of underlying SwiftUI controls.
    func multiFingerLongPress(
        enabled: Bool,
        fingerCount: Int,
        perform: @escaping () -> Void
    ) -> some View {
        background(
            WindowGestureInstaller(
                enabled: enabled,
                fingerCount: fingerCount,
                perform: perform
            )
            // Zero-sized — we only need a UIViewRepresentable handle so
            // we can observe `didMoveToWindow` and install our recognizer
            // on the resolved UIWindow. The view itself draws nothing.
            .frame(width: 0, height: 0)
        )
    }
}

private struct WindowGestureInstaller: UIViewRepresentable {
    let enabled: Bool
    let fingerCount: Int
    let perform: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(perform: perform) }

    func makeUIView(context: Context) -> WindowAttachableView {
        let view = WindowAttachableView()
        view.coordinator = context.coordinator
        view.requestedFingerCount = max(2, min(3, fingerCount))
        view.requestedEnabled = enabled
        return view
    }

    func updateUIView(_ uiView: WindowAttachableView, context: Context) {
        context.coordinator.perform = perform
        uiView.requestedFingerCount = max(2, min(3, fingerCount))
        uiView.requestedEnabled = enabled
        uiView.refreshRecognizer()
    }

    @MainActor
    final class Coordinator {
        var perform: () -> Void
        init(perform: @escaping () -> Void) { self.perform = perform }

        @objc func handle(_ sender: UILongPressGestureRecognizer) {
            // Fire on `.began` only — the recognizer stays alive
            // through `.changed`/`.ended` while the user keeps
            // holding ; we want a single toggle per press.
            guard sender.state == .began else { return }
            perform()
        }
    }
}

/// A zero-sized UIView whose only job is to grab its hosting UIWindow
/// and install / remove a window-level long-press recogniser when its
/// settings change or it moves between windows (sheet present, scene
/// reconnect, …).
private final class WindowAttachableView: UIView {
    weak var coordinator: WindowGestureInstaller.Coordinator?
    var requestedFingerCount: Int = 2
    var requestedEnabled: Bool = true
    private weak var recognizer: UILongPressGestureRecognizer?
    private weak var attachedWindow: UIWindow?

    override func didMoveToWindow() {
        super.didMoveToWindow()
        // Detach from the previous window (if any) before attaching to
        // the new one — otherwise we'd leak the recognizer in scene
        // transitions.
        detachRecognizer()
        guard window != nil else { return }
        installRecognizer()
    }

    func refreshRecognizer() {
        // Settings changed — rebuild the recognizer with the new
        // touch count / enabled flag. `numberOfTouchesRequired` is
        // not live-mutable in a way that's reliable across iOS
        // versions, so we recreate to be safe.
        detachRecognizer()
        installRecognizer()
    }

    private func installRecognizer() {
        guard let window, let coordinator else { return }
        let recogniser = UILongPressGestureRecognizer(
            target: coordinator,
            action: #selector(WindowGestureInstaller.Coordinator.handle(_:))
        )
        recogniser.numberOfTouchesRequired = requestedFingerCount
        recogniser.minimumPressDuration = 0.5
        // Critical : never cancel the underlying touches. Without this,
        // a long-press near a Button area would swallow the tap.
        recogniser.cancelsTouchesInView = false
        recogniser.delaysTouchesBegan = false
        recogniser.delaysTouchesEnded = false
        recogniser.isEnabled = requestedEnabled
        window.addGestureRecognizer(recogniser)
        self.recognizer = recogniser
        self.attachedWindow = window
    }

    private func detachRecognizer() {
        if let recognizer, let attachedWindow {
            attachedWindow.removeGestureRecognizer(recognizer)
        }
        recognizer = nil
        attachedWindow = nil
    }

    deinit {
        // On main actor because the recognizer add/remove API is
        // implicitly MainActor in modern UIKit ; the view is owned
        // by the SwiftUI render thread which runs on main.
        MainActor.assumeIsolated { detachRecognizer() }
    }
}
#else
public extension View {
    /// Fingers held down on the screen: a Mac has no screen to hold.
    func multiFingerLongPress(
        enabled: Bool,
        fingerCount: Int,
        perform: @escaping () -> Void
    ) -> some View {
        self
    }
}
#endif
