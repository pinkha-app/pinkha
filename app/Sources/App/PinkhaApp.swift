import SwiftUI
import PinkhaCore
import PinkhaComposer

/// Application entry point.
@main
struct PinkhaApp: App {
    /// Lives at the App level so the accent color and other prefs
    /// propagate to every view in the hierarchy via the environment.
    /// `@State` + `.environment(settings)` is the iOS 26 shape for
    /// owning an `@Observable` class at the app root — the macro
    /// handles SwiftUI tracking automatically, so the `@StateObject`
    /// / `.environmentObject(_:)` pair from iOS 17 is no longer needed.
    @State private var settings = AppSettings()
    /// Bridges Home Screen Quick Actions (long-press the app icon)
    /// back into SwiftUI. The delegate dispatches via NotificationCenter,
    /// `Composer` listens and triggers the matching flow.
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    /// The app comes out of the dark the splash ends in: the night clears
    /// while the app settles into place. The splash leaves the tree after.
    @State private var showingSplash = true
    @State private var isOutOfTheDark = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private static let comingOut = Animation.easeInOut(duration: 1.1)

    init() {
        Observability.start()
    }

    var body: some Scene {
        WindowGroup {
            ZStack {
                // Note : no app-level `.tint(...)` — accent is opt-in
                // per button. `AppSettings.accentColor` is still
                // available to specific call sites (search spotlight
                // tint, future explicit-accent buttons) but the
                // default for every system control is the neutral
                // material/label color, matching Apple's own apps.
                ContentView()
                    .environment(settings)
                    // User-controlled appearance override : `.system`
                    // returns `nil` so iOS keeps its own choice; the
                    // explicit `.light` / `.dark` modes force the
                    // scheme app-wide. Repaints live when the user
                    // flips the picker in Settings.
                    .preferredColorScheme(settings.appearance.colorScheme)
                    // Wire haptic feedback on every `Button` tap by
                    // default. Children that explicitly opt out
                    // (`.buttonStyle(.plain)`, system Picker rows,
                    // etc.) keep their own behaviour ; everything
                    // else gets a soft selection click for free.
                    .buttonStyle(HapticTapStyle())
                    // Text with no font of its own starts from the Mac's
                    // chosen size (`MacTextSize`); iPhone and iPad keep
                    // the system's default untouched.
                    .pinkhaMacDefaultFont()
                    .scaleEffect(isOutOfTheDark || reduceMotion ? 1 : 0.95)
                if showingSplash {
                    SplashView(whenDarkAgain: comeOutOfTheDark)
                        .opacity(isOutOfTheDark ? 0 : 1)
                        .allowsHitTesting(!isOutOfTheDark)
                        .zIndex(1)
                }
            }
            #if DEBUG && targetEnvironment(macCatalyst)
            .task { await MacWindowSnapshot.runIfRequested() }
            #endif
            #if DEBUG
            .modifier(ClayPotUnderTest())
            #endif
            .task { MacContrast.raise() }
            .task {
                // Honour the stored appearance preference at cold
                // launch — `AppSettings.init()` can't apply it
                // because no UIWindowScene is connected yet. Doing
                // it here (the first SwiftUI task on screen) is safe :
                // the splash window is already up.
                settings.applyAppearanceToWindows()
                // Hook a window-level pan recognizer that ends
                // editing on a strong downward swipe — fall-back
                // for sheets too short for `.scrollDismissesKeyboard`
                // to engage on its own.
                GlobalKeyboardDismissPan.shared.installIfNeeded()
                // The splash leaves by itself (`whenDarkAgain`). Should the
                // pot never be drawn, the app must open all the same.
                try? await Task.sleep(for: .seconds(7))
                comeOutOfTheDark()
            }
        }
        .commands { PinkhaCommands() }
    }

    private func comeOutOfTheDark() {
        guard !isOutOfTheDark else { return }
        withAnimation(Self.comingOut) { isOutOfTheDark = true } completion: { showingSplash = false }
    }
}
