import SwiftUI
import PinkhaClayPot
import PinkhaCore

/// What a cold launch shows first: the dark, and a ray of light that goes over
/// the clay pot from left to right and brings it out. The splash then
/// dissolves into the app. It is dark in light mode too, like the
/// `UILaunchScreen` before it (`LaunchNight`): the ray needs the night.
struct SplashView: View {
    /// The size `render-clay-pot.sh still` draws for.
    private static let side: CGFloat = 220

    /// Set by the parent in its own animation: the pot grows a little as the
    /// whole splash fades, which reads as opening rather than as a cut.
    var isDismissing: Bool
    var whenLit: () -> Void

    var body: some View {
        ZStack {
            Color("LaunchNight")
                .ignoresSafeArea()
            OpeningPotView(still: Image("LaunchPot"), moves: SplashTest.movesPot, whenLit: whenLit)
                .frame(width: Self.side, height: Self.side)
                .scaleEffect(isDismissing ? 1.08 : 1)
                .offset(y: -15)
                .accessibilityHidden(true)
        }
    }
}

/// A test launches the app dozens of times and never looks at the splash: the
/// pot does not move there, unless `--ui-test-splash` asks for it.
@MainActor
enum SplashTest {
    private static let isLookedAt = ProcessInfo.processInfo.arguments.contains("--ui-test-splash")
    static let movesPot = isLookedAt ? true : !PinkhaStore.isEphemeralRun
}
