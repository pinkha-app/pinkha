#if canImport(UIKit)
import SwiftUI

/// The pot while the app opens: nothing but the dark, then the ray of
/// `PotDawn`. The dark hides the time the pot takes to be made. With Reduce
/// Motion, or on a device too slow, a still of the pot fades in instead.
public struct OpeningPotView: View {
    /// Sharp enough for a pot this small, and baked four times faster than
    /// the one of `ClayPotView`.
    private static let textureSide = 1024
    private static let longestDark: Duration = .seconds(1.2)
    private static let stillFade = 0.5

    private enum Stage { case dark, dawn, still }

    private let still: Image
    private let moves: Bool
    private let whenLit: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var studio: PotStudio?
    @State private var stage = Stage.dark

    /// `still` is square, as this view must be. `whenLit` is called once the
    /// pot is in full light.
    public init(still: Image, moves: Bool = true, whenLit: @escaping () -> Void) {
        self.still = still
        self.moves = moves
        self.whenLit = whenLit
    }

    public var body: some View {
        ZStack {
            if let studio, stage != .still {
                DawnRepresentable(studio: studio, whenItBegins: { stage = .dawn }, whenLit: whenLit)
            }
            still
                .resizable()
                .scaledToFit()
                .opacity(stage == .still ? 1 : 0)
        }
        .allowsHitTesting(false)
        .task {
            guard moves, !reduceMotion else { return showStill() }
            studio = try? await PotStudio(textureSide: Self.textureSide)
            if studio == nil { showStill() }
        }
        .task {
            try? await Task.sleep(for: Self.longestDark)
            if stage == .dark { showStill() }
        }
    }

    private func showStill() {
        guard stage == .dark else { return }
        withAnimation(.easeOut(duration: Self.stillFade)) { stage = .still } completion: { whenLit() }
    }
}

private struct DawnRepresentable: UIViewRepresentable {
    let studio: PotStudio
    let whenItBegins: () -> Void
    let whenLit: () -> Void

    func makeUIView(context: Context) -> PotSurface {
        let surface = PotSurface()
        surface.reducesMotion = true
        surface.waitForDawn(whenItBegins: whenItBegins, whenLit: whenLit)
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
