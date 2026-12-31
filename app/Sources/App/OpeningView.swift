import SwiftUI

/// The app under its opening screen. It comes out of the dark the splash ends
/// in, by a fade alone: scaled, the navigation bar takes another safe area and
/// the page jumps when it lands.
///
/// This state must live in a view: an animation started from a `@State` of the
/// `App` does not reach the views of its window, and the splash is cut.
struct OpeningView<Content: View>: View {
    @ViewBuilder var content: Content

    @State private var showingSplash = true
    @State private var isOutOfTheDark = false

    private let comingOut = Animation.easeInOut(duration: 1.1)
    /// Should the pot never be drawn, the app must open all the same.
    private let longestOpening = Duration.seconds(7)

    var body: some View {
        ZStack {
            content
                // Under the splash, it can be neither seen nor touched.
                .accessibilityHidden(showingSplash && !isOutOfTheDark)
                .environment(\.hasOpened, !showingSplash)
            if showingSplash {
                SplashView(whenDarkAgain: comeOutOfTheDark)
                    .opacity(isOutOfTheDark ? 0 : 1)
                    .allowsHitTesting(!isOutOfTheDark)
                    .zIndex(1)
            }
        }
        .task {
            try? await Task.sleep(for: longestOpening)
            comeOutOfTheDark()
        }
    }

    private func comeOutOfTheDark() {
        guard !isOutOfTheDark else { return }
        withAnimation(comingOut) { isOutOfTheDark = true } completion: { showingSplash = false }
    }
}
