#if canImport(UIKit)
import SwiftUI
import simd

/// The pot of the app icon, to turn in one's hands. It turns slowly by itself;
/// a finger turns it, a pinch brings it closer, a double tap puts it back.
public struct ClayPotView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    @State private var hands = PotHands()
    @State private var studio: PotStudio?
    @State private var failed = false
    @State private var isOnScreen = false

    public init() {}

    public var body: some View {
        ZStack {
            if failed {
                ContentUnavailableView("The pot could not be drawn", systemImage: "cup.and.saucer")
            } else {
                PotRepresentable(hands: hands, studio: studio,
                                 isShown: isOnScreen && scenePhase != .background,
                                 reducesMotion: reduceMotion)
                    .opacity(studio == nil ? 0 : 1)
                    .accessibilityElement()
                    .accessibilityHidden(studio == nil)
                    .accessibilityLabel("Clay pot")
                    .accessibilityHint("Swipe up or down to turn it.")
                    .accessibilityAddTraits(.isImage)
                    .accessibilityIdentifier("clay-pot")
                    .accessibilityAdjustableAction { direction in
                        hands.move { $0.turnAroundItself(by: direction == .increment ? .pi / 4 : -.pi / 4) }
                    }
                    .accessibilityAction(named: "Look inside") { hands.move { $0.go(to: PotMotion.intoTheMouth) } }
                    .accessibilityAction(named: "Look underneath") { hands.move { $0.go(to: PotMotion.underneath) } }
                    .accessibilityAction(named: "Put it back") { hands.move { $0.goHome() } }
                if studio == nil { ProgressView().controlSize(.large) }
            }
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.5), value: studio == nil)
        .onAppear { isOnScreen = true }
        .onDisappear { isOnScreen = false }
        .task {
            guard studio == nil else { return }
            do {
                studio = try await PotStudio(textureSide: 2048)
            } catch is CancellationError {
                return
            } catch {
                failed = true
            }
        }
    }
}

/// Lets SwiftUI move the pot without owning the view that draws it.
@MainActor
final class PotHands {
    weak var surface: PotSurface?
    func move(_ change: (inout PotMotion) -> Void) { surface?.move(change) }
}

private struct PotRepresentable: UIViewRepresentable {
    let hands: PotHands
    let studio: PotStudio?
    let isShown: Bool
    let reducesMotion: Bool

    final class Coordinator { var presented: PotStudio? }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> PotSurface {
        let surface = PotSurface()
        // A Mac's window is wide where a phone is narrow: framed by its width,
        // the pot filled it. It keeps the room it has on the iPhone.
        #if targetEnvironment(macCatalyst)
        surface.widestAspect = PotStudio.phoneAspect
        #endif
        hands.surface = surface
        return surface
    }

    func updateUIView(_ surface: PotSurface, context: Context) {
        if surface.reducesMotion != reducesMotion { surface.reducesMotion = reducesMotion }
        if surface.isShown != isShown { surface.isShown = isShown }
        if let studio, context.coordinator.presented !== studio {
            context.coordinator.presented = studio
            surface.present(studio)
        }
    }

    static func dismantleUIView(_ surface: PotSurface, coordinator: Coordinator) {
        surface.isShown = false
    }
}
#endif
