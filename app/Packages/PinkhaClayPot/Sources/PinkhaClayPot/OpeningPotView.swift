#if canImport(UIKit)
import SwiftUI

/// The pot while the app opens: nothing but the dark, the light of
/// `PotOpening` going over it, and the dark again. The first dark hides the
/// time the pot takes to be made. With Reduce Motion, or on a device too slow,
/// a still of the pot fades in and out instead.
public struct OpeningPotView: View {
    /// Sharp enough for a pot this small, and baked four times faster than
    /// the one of `ClayPotView`.
    private static let textureSide = 1024
    private static let longestDark: Duration = .seconds(1.2)
    private static let stillFade = 0.5

    private static let stillStays: Duration = .milliseconds(300)

    private enum Stage { case dark, light, still, darkAgain }

    private let still: Image
    private let moves: Bool
    private let whenDarkAgain: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var studio: PotStudio?
    @State private var stage = Stage.dark

    /// `still` is square, as this view must be. `whenDarkAgain` is
    /// called once the light has gone.
    public init(still: Image, moves: Bool = true, whenDarkAgain: @escaping () -> Void) {
        self.still = still
        self.moves = moves
        self.whenDarkAgain = whenDarkAgain
    }

    public var body: some View {
        ZStack {
            if let studio, stage == .dark || stage == .light {
                OpeningRepresentable(studio: studio, whenItBegins: { stage = .light }, whenDarkAgain: {
                    // Unlit, the pot still hides what is behind it: left there,
                    // it stands out in black on the app that appears.
                    stage = .darkAgain
                    whenDarkAgain()
                })
                .transition(.identity)
            }
            still
                .resizable()
                .scaledToFit()
                .opacity(stage == .still ? 1 : 0)
        }
        .allowsHitTesting(false)
        .task {
            guard moves, !reduceMotion else { return showStill() }
            let made = try? await PotStudio(textureSide: Self.textureSide)
            guard stage == .dark else { return }
            guard let made else { return showStill() }
            studio = made
        }
        .task {
            try? await Task.sleep(for: Self.longestDark)
            // A pot that is made goes to the end: the still would cut it as it
            // begins.
            if studio == nil { showStill() }
        }
    }

    private func showStill() {
        guard stage == .dark else { return }
        withAnimation(.easeOut(duration: Self.stillFade)) { stage = .still } completion: {
            Task {
                try? await Task.sleep(for: Self.stillStays)
                withAnimation(.easeIn(duration: Self.stillFade)) { stage = .darkAgain } completion: { whenDarkAgain() }
            }
        }
    }
}

private struct OpeningRepresentable: UIViewRepresentable {
    let studio: PotStudio
    let whenItBegins: () -> Void
    let whenDarkAgain: () -> Void

    func makeUIView(context: Context) -> PotSurface {
        let surface = PotSurface()
        surface.reducesMotion = true
        surface.open(whenItBegins: whenItBegins, whenDarkAgain: whenDarkAgain)
        surface.present(studio)
        surface.isShown = true
        return surface
    }

    func updateUIView(_ surface: PotSurface, context: Context) {}

    static func dismantleUIView(_ surface: PotSurface, coordinator: ()) {
        surface.isShown = false
    }
}
#endif
