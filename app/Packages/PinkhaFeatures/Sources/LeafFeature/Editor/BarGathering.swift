import SwiftUI
import UIKit
import PinkhaCore

/// Whether the bar of a leaf has gathered into its lock (#670). Scrolling
/// down gathers it as soon as it is meant; scrolling up spreads it again; the
/// top of the leaf always spreads it.
///
/// How far the page is counts from its top, over rows the list has not drawn
/// yet and whose height it guesses. Coming to them corrects the height of the
/// page and how far it is, by hundreds of points, while nothing moves on
/// screen. Whatever comes with a new height is therefore no scroll.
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
    private var lastOffset: CGFloat = 0
    private var lastEnd: CGFloat = 0

    /// `offset` is how far the page is from its top; `end`, the furthest it
    /// can go, so that the bounce at the bottom is no scroll up.
    mutating func scrolled(to offset: CGFloat, end: CGFloat, byFinger: Bool) {
        let offset = min(offset, max(end, 0))
        let step = offset - lastOffset, isSameHeight = end == lastEnd
        (lastOffset, lastEnd) = (offset, end)
        guard offset > Self.topZone else { return spread(at: offset) }
        guard byFinger else {
            turn = offset
            return
        }
        guard isSameHeight else {
            turn += step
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
    /// The page draws the controls in the bar's place: as they gather, once
    /// gathered, and until they are back in the bar. Whatever the bar holds
    /// calls for the blur of the whole bar, which can only shrink without it.
    private(set) var isOnPage = false
    /// The bar is still taking its buttons away, or bringing them back.
    private(set) var isBarSettling = false
    /// 1 behind the spread bar, 0 once the lock is alone.
    private(set) var blurShare: CGFloat = 1
    /// What the title leaves to the buttons.
    private(set) var widths: [BarButton: CGFloat] = [:]
    /// Where the bar has them, on the screen. It moves them at every image
    /// while it settles, and nothing is to be drawn again for that.
    @ObservationIgnored private var places: [BarButton: CGRect] = [:]
    /// The same, as the page took over.
    private(set) var placesAtRest: [BarButton: CGRect] = [:]
    /// Out from the moment the bar gathers until it has settled again: the bar
    /// would carry it across the page while its buttons come and go.
    private(set) var hasTitle = true
    @ObservationIgnored var titlePlace: CGRect?
    /// Where the title was as the bar gathered; it fades there.
    private(set) var titleAtRest: CGRect?
    @ObservationIgnored private var rule = BarGathering()
    @ObservationIgnored private var handover: Task<Void, Never>?
    @ObservationIgnored var isFingerDriven = false
    @ObservationIgnored var reducesMotion = false

    /// UIKit changes what the bar holds at its own pace, whatever the
    /// animation it is asked in.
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

    func note(_ button: BarButton, at place: CGRect) {
        places[button] = place
        if widths[button] != place.width { widths[button] = place.width }
    }

    func spread() {
        rule.spread()
        show()
    }

    private func show() {
        guard rule.isGathered != isGathered else { return }
        if rule.isGathered { gather() } else { open() }
    }

    /// Without a bounce: the lock arrives, and stays.
    var motion: Animation {
        reducesMotion ? .easeInOut(duration: 0.2) : .smooth(duration: 0.4)
    }

    private func gather() {
        withTransaction(Self.still) {
            titleAtRest = hasTitle ? titlePlace : nil
            hasTitle = false
        }
        takeOver()
        withAnimation(motion) {
            isGathered = true
            blurShare = 0
        }
        onceTheBarSettles { $0.isBarSettling = false }
    }

    private func open() {
        takeOver()
        titleAtRest = nil
        withAnimation(motion) {
            isGathered = false
            blurShare = 1
        }
        onceTheBarSettles {
            $0.isBarSettling = false
            $0.isOnPage = false
        }
    }

    /// From one place to the same one: nothing of it is to be seen.
    private func takeOver() {
        withTransaction(Self.still) {
            if !isOnPage { placesAtRest = places }
            isOnPage = true
            isBarSettling = true
        }
    }

    private func onceTheBarSettles(_ change: @escaping (BarGatherer) -> Void) {
        handover?.cancel()
        handover = Task {
            try? await Task.sleep(for: Self.barSettles)
            guard !Task.isCancelled else { return }
            withTransaction(Self.still) { change(self) }
            if !isOnPage { withAnimation(.easeOut(duration: 0.2)) { hasTitle = true } }
        }
    }

    private static var still: Transaction {
        var still = Transaction()
        still.disablesAnimations = true
        return still
    }
}
