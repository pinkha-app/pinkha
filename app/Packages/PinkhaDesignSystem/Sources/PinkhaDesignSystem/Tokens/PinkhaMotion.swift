import SwiftUI

// MARK: - Motion tokens
//
// Named animation presets that map to Apple's WWDC-taught motion tiers:
// `fast` for micro-feedback (button press, chip select), `default` for
// standard state transitions, `emphasized` for content changes that
// carry meaning (opening a leaf, entering reader mode), `smooth` for
// scroll-tracking interpolations.
//
// The tokens are `Animation` values — use with `withAnimation(_:)` or
// `.animation(_:value:)`. Do not compose ad-hoc timing curves in
// features when a token fits — the vocabulary keeps motion coherent.

public enum PinkhaMotion {
    /// 0.15 s — micro-feedback (press, hover, toggle).
    public static let fast: Animation = .easeInOut(duration: 0.15)
    /// 0.25 s — standard state transitions.
    public static let `default`: Animation = .easeInOut(duration: 0.25)
    /// 0.35 s — emphasized content transitions (mode change, sheet).
    public static let emphasized: Animation = .easeInOut(duration: 0.35)
    /// Spring — scroll-tracked interpolation (offset changes, drag response).
    public static let smooth: Animation = .interpolatingSpring(
        mass: 1, stiffness: 240, damping: 32
    )

    // MARK: Things that have a body
    //
    // Cards, pages, a group sliding in: objects the finger moves, which
    // settle with a little weight. Restraint over flourish: one bounce at
    // most, and none on a page.

    /// Cards changing place, a control changing shape.
    public static let settle: Animation = .spring(response: 0.38, dampingFraction: 0.74)
    /// A card that grows into the page it holds.
    public static let unfold: Animation = .spring(response: 0.42, dampingFraction: 0.72)
    /// Cards closing the gap one of them left.
    public static let closeRanks: Animation = .spring(duration: 0.55, bounce: 0.28)
    /// A whole screen sliding beside another. No overshoot: the edge of the
    /// next one would show.
    public static let page: Animation = .spring(duration: 0.55, bounce: 0)
    /// The mark of what is active, going from one object to another.
    public static let glide: Animation = .spring(duration: 0.6, bounce: 0.25)

    /// The `rank`th object of a series coming in. The wait stops growing past
    /// the twelfth: nothing on screen may look late.
    public static func cascade(_ rank: Int) -> Animation {
        .spring(response: 0.32, dampingFraction: 0.66).delay(Double(min(rank, 12)) * 0.028)
    }
}

public extension View {
    /// Comes in after the ones before it: a rise of 8 pt out of nothing.
    /// `nil`, and Reduce Motion: it is there at once.
    func pinkhaAppears(rank: Int?) -> some View { modifier(CascadingAppearance(rank: rank)) }
}

private struct CascadingAppearance: ViewModifier {
    let rank: Int?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hasAppeared = false

    private var isShown: Bool { hasAppeared || reduceMotion || rank == nil }

    func body(content: Content) -> some View {
        content
            .opacity(isShown ? 1 : 0)
            .offset(y: isShown ? 0 : 8)
            .onAppear {
                guard !hasAppeared, let rank else { return }
                withAnimation(PinkhaMotion.cascade(rank)) { hasAppeared = true }
            }
    }
}
