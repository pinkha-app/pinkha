import SwiftUI
import UIKit
import PinkhaCore

/// Whether the bar of a leaf has gathered into its lock (#670). Scrolling
/// down gathers it as soon as it is meant; scrolling up spreads it again; the
/// top of the leaf always spreads it.
///
/// Nothing the bar does moves a safe area or an inset, so what it does cannot
/// come back as a scroll. The two distances are there for the finger that
/// rests, not for that.
struct BarGathering: Equatable {
    static let downToGather: CGFloat = 6
    static let upToSpread: CGFloat = 20
    /// The top of the leaf, a finger's hesitation included.
    static let topZone: CGFloat = 12

    private(set) var isGathered = false
    /// The furthest the page went against the change that is waited for: the
    /// highest place while spread, the lowest while gathered.
    private var turn: CGFloat = 0

    /// `offset` is how far the page is from its top; `end`, the furthest it
    /// can go, so that the bounce at the bottom is no scroll up.
    mutating func scrolled(to offset: CGFloat, end: CGFloat, byFinger: Bool) {
        let offset = min(offset, max(end, 0))
        guard offset > Self.topZone else { return spread(at: offset) }
        guard byFinger else {
            turn = offset
            return
        }
        if isGathered {
            turn = max(turn, offset)
            if turn - offset >= Self.upToSpread { spread(at: offset) }
        } else {
            turn = min(turn, offset)
            guard offset - turn >= Self.downToGather else { return }
            isGathered = true
            turn = offset
        }
    }

    mutating func spread(at offset: CGFloat = 0) {
        isGathered = false
        turn = offset
    }
}

/// Follows the scroll for `BarGathering` without a redraw per image: SwiftUI
/// only sees `isGathered`, and only when it changes.
@MainActor
@Observable
final class BarGatherer {
    private(set) var isGathered = false
    /// The lock stands on the page, and the bar is empty. Whatever the bar
    /// holds calls for the blur of the whole bar, which can only shrink then.
    private(set) var isLockOnPage = false
    /// 1 behind the spread bar, 0 once the lock is alone.
    private(set) var blurShare: CGFloat = 1
    @ObservationIgnored private var rule = BarGathering()
    @ObservationIgnored private var handover: Task<Void, Never>?
    @ObservationIgnored var isFingerDriven = false
    @ObservationIgnored var reducesMotion = false

    /// UIKit closes the bar's glass at its own pace, whatever the animation it
    /// is asked in. Emptied before that, the bar leaves a disc behind.
    private static let barSettles: Duration = .milliseconds(600)

    /// The bar of the iPad and of the Mac has room, and keeps the system's
    /// own behaviour.
    static let isOffered = UIDevice.current.userInterfaceIdiom == .phone

    func scrolled(to offset: CGFloat, end: CGFloat) {
        guard Self.isOffered else { return }
        // VoiceOver reads the bar from anywhere: it must be there.
        guard !UIAccessibility.isVoiceOverRunning else { return spread() }
        rule.scrolled(to: offset, end: end, byFinger: isFingerDriven)
        show()
    }

    func spread() {
        rule.spread()
        show()
    }

    private func show() {
        guard rule.isGathered != isGathered else { return }
        if rule.isGathered { gather() } else { open() }
    }

    private var motion: Animation {
        reducesMotion ? .easeInOut(duration: 0.2) : .spring(duration: 0.42, bounce: 0.18)
    }

    private func gather() {
        withAnimation(motion) { isGathered = true }
        handover = Task {
            try? await Task.sleep(for: Self.barSettles)
            guard !Task.isCancelled else { return }
            // From one place to the same one: nothing of it is to be seen.
            var still = Transaction()
            still.disablesAnimations = true
            withTransaction(still) { isLockOnPage = true }
            withAnimation(.easeOut(duration: 0.25)) { blurShare = 0 }
        }
    }

    private func open() {
        handover?.cancel()
        withAnimation(motion) {
            isGathered = false
            isLockOnPage = false
            blurShare = 1
        }
    }
}
