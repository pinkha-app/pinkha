import Observation
import PinkhaDesignSystem
import SwiftUI
import UIKit

/// Where the row of groups is, and what leads it: the finger, on the page or
/// on the bar, then the throw.
///
/// Apart from the screen, because the position changes at every frame: read
/// in the body of the Desk, it would draw every card again each time. Only
/// the row, the bar and the new group's card read it.
@MainActor
@Observable
final class GroupPager {
    /// 2.4 is 40 % of the way from group 2 to group 3.
    private(set) var position: Double = 0
    /// Changes only when going from one group to another.
    private(set) var nearest = 0
    /// The pages drawn. The neighbours are, ahead of time, at rest: drawing
    /// them in the middle of a gesture makes it stutter.
    private(set) var mounted = 0...1
    private(set) var isSwipingPage = false
    /// Where the page rests, or is about to.
    private(set) var heading = 0
    /// Where the eye sees the page at rest. The current group changes there,
    /// not when the finger lets go: changing it draws the cards again, and
    /// the throw would pay for it.
    private(set) var landed = 0

    /// The rank of the last group: past it, a new one shows.
    var lastGroup = 0 {
        didSet {
            guard lastGroup != oldValue else { return }
            attractionSpring = nil
            isAttracted = GroupPaging.isAttracted(at: pull, already: false)
            attraction = isAttracted ? 1 : 0
            place(at: position)
        }
    }
    /// How far the last group has been pulled away, from 0 to 1.
    var pull: Double { min(max(position - Double(lastGroup), 0), 1) }
    /// Past the notch: the new group comes without waiting for the finger.
    private(set) var isAttracted = false
    /// How far it has come, from 0 to 1: a spring, never a jump.
    private(set) var attraction: Double = 0
    var shownPosition: Double { position + (pull > 0 ? (1 - pull) * attraction : 0) }

    @ObservationIgnored var reduceMotion = false
    /// Told when the page starts moving and when it rests. Not a property to
    /// observe: the Desk would draw itself again as the finger sets off.
    @ObservationIgnored var onMotion: ((_ isMoving: Bool) -> Void)?
    @ObservationIgnored private var isMoving = false {
        didSet { if isMoving != oldValue { onMotion?(isMoving) } }
    }

    @ObservationIgnored private var spring: PageSpring?
    @ObservationIgnored private var startedAt: TimeInterval = 0
    @ObservationIgnored private var attractionSpring: PageSpring?
    @ObservationIgnored private var attractedAt: TimeInterval = 0
    @ObservationIgnored private var arrival: (() -> Void)?
    @ObservationIgnored private var isSeenLanded = true
    @ObservationIgnored private var clock: CADisplayLink?

    static let landing = 0.5
    private static let attractionDuration = 0.4

    /// Without a move.
    func jump(to rank: Int) {
        stop()
        heading = rank
        place(at: Double(rank))
        if landed != rank { landed = rank }
        mounted = max(0, rank - 1)...(rank + 1)
        isMoving = false
    }

    /// A finger comes down: the page stops where it is.
    func hold() {
        stop()
        arrival = nil
    }

    func beginPageSwipe() {
        hold()
        isSwipingPage = true
    }

    func endPageSwipe() { isSwipingPage = false }

    func move(to position: Double) {
        stop()
        isMoving = true
        place(at: position)
    }

    func settle(
        on rank: Int, velocity: Double = 0, duration: Double = landing, arrived: (() -> Void)? = nil
    ) {
        stop()
        heading = rank
        arrival = arrived
        isSeenLanded = false
        guard !reduceMotion, abs(position - Double(rank)) > 0.0008 || abs(velocity) > 0.01 else { return finish() }
        isMoving = true
        spring = PageSpring(from: position, velocity: velocity, to: Double(rank), duration: duration)
        startedAt = CACurrentMediaTime()
        startClock()
    }

    /// One clock for two springs: the page, and the new group that comes
    /// while the finger still holds the page.
    private func startClock() {
        guard clock == nil else { return }
        let clock = CADisplayLink(target: Tick(self), selector: #selector(Tick.fire))
        clock.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
        clock.add(to: .main, forMode: .common)
        self.clock = clock
    }

    fileprivate func advance(to instant: TimeInterval) {
        if let attractionSpring {
            let elapsed = max(0, instant - attractedAt)
            let isDone = attractionSpring.isAtRest(after: elapsed)
            attraction = isDone ? attractionSpring.target : attractionSpring.position(after: elapsed)
            if isDone { self.attractionSpring = nil }
        }
        guard let spring else { return stopClockIfIdle() }
        let elapsed = max(0, instant - startedAt)
        guard !spring.isAtRest(after: elapsed) else { return finish() }
        place(at: spring.position(after: elapsed))
        // Four points from the end: the rest of the way does not show.
        if !isSeenLanded, abs(position - spring.target) < 0.01, spring.velocity(after: elapsed) < 0.3 {
            announceLanding()
        }
    }

    /// A display link holds on to its target; this one does not hold on to
    /// the pager.
    private final class Tick {
        weak var pager: GroupPager?
        init(_ pager: GroupPager) { self.pager = pager }

        @MainActor @objc func fire(_ link: CADisplayLink) {
            guard let pager else { return link.invalidate() }
            pager.advance(to: link.targetTimestamp)
        }
    }

    private func finish() {
        jump(to: heading)
        announceLanding()
    }

    private func announceLanding() {
        isSeenLanded = true
        if landed != heading { landed = heading }
        let arrived = arrival
        arrival = nil
        arrived?()
    }

    private func stop() {
        spring = nil
        stopClockIfIdle()
    }

    private func stopClockIfIdle() {
        guard spring == nil, attractionSpring == nil else { return }
        clock?.invalidate()
        clock = nil
    }

    private func attractOrLetGo() {
        let isCaught = GroupPaging.isAttracted(at: pull, already: isAttracted)
        guard isCaught != isAttracted else { return }
        isAttracted = isCaught
        let target: Double = isCaught ? 1 : 0
        guard !reduceMotion else { return attraction = target }
        let now = CACurrentMediaTime()
        let velocity = attractionSpring?.velocity(after: max(0, now - attractedAt)) ?? 0
        attractionSpring = PageSpring(
            from: attraction, velocity: velocity, to: target, duration: Self.attractionDuration)
        attractedAt = now
        startClock()
    }

    private func place(at new: Double) {
        if position != new { position = new }
        attractOrLetGo()
        let rank = pull > 0 ? lastGroup + (isAttracted ? 1 : 0) : max(0, Int(new.rounded()))
        if nearest != rank { nearest = rank }
        let shown = max(0, Int(new.rounded(.down)))...max(0, Int(new.rounded(.up)))
        if shown.lowerBound < mounted.lowerBound || shown.upperBound > mounted.upperBound {
            mounted = min(shown.lowerBound, mounted.lowerBound)...max(shown.upperBound, mounted.upperBound)
        }
    }
}

/// The row follows the position, and nothing it carries is drawn again.
struct FollowsGroupPager: ViewModifier {
    let pager: GroupPager
    let pageWidth: CGFloat

    func body(content: Content) -> some View {
        content.offset(x: -pager.shownPosition * pageWidth)
    }
}

/// Only the page being reached can be touched, from the moment it is let go.
struct TouchableWhenHeaded: ViewModifier {
    let pager: GroupPager
    let rank: Int

    func body(content: Content) -> some View { content.allowsHitTesting(pager.heading == rank) }
}

/// Behind the last group, the next one: pulling further uncovers a card,
/// small and blurred, that sharpens as it comes. Let go far enough, it
/// becomes the page and its name is typed there.
struct NewGroupReveal: View {
    let pager: GroupPager
    let pageWidth: CGFloat
    /// The card has the shape of the whole screen, and once scaled it cannot
    /// reach past the safe area by itself.
    let screenInsets: EdgeInsets
    let isNaming: Bool
    @Binding var name: String
    let isFocused: FocusState<Bool>.Binding
    let create: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    static var defaultName: String { String(localized: "New group") }

    private static let heldScale = 0.95
    private static let screenCorner: CGFloat = 55

    var body: some View {
        if pager.pull > 0 {
            ZStack {
                card
                    .scaleEffect(scale)
                    .scaleEffect(isNaming || reduceMotion ? 1 : Self.heldScale)
                    .animation(reduceMotion ? nil : .spring(duration: 0.4, bounce: 0), value: isNaming)
                    .blur(radius: reduceMotion ? 0 : 24 * (1 - ramp(from: 0.2, to: 0.55)))
                    .opacity(ramp(from: 0.12, to: 0.45))
                lastPage
            }
        }
    }

    /// Small under the finger, it grows at once when the notch draws it in,
    /// and gives a little under a finger that comes back.
    private var scale: CGFloat {
        guard !reduceMotion else { return 1 }
        let small = (0.74 + 0.05 * pager.pull) / Self.heldScale
        let caught = isNaming ? 1 : 1 - 0.35 * (1 - pager.pull)
        return small + (caught - small) * pager.attraction
    }

    private func ramp(from start: Double, to end: Double) -> Double {
        min(max((pager.pull - start) / (end - start), 0), 1)
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                if isNaming {
                    TextField(Self.defaultName, text: $name)
                        .focused(isFocused)
                        .submitLabel(.done)
                        .onSubmit(create)
                        .accessibilityIdentifier("new-group-name")
                } else {
                    Text(verbatim: Self.defaultName)
                        .lineLimit(1)
                        .foregroundStyle(.secondary)
                }
            }
            .font(.pinkha(.largeTitle).bold())
            .padding(.horizontal, PinkhaLayout.largeTitleMargin)
            Spacer(minLength: 0)
            Image(systemName: "plus.square.fill.on.square.fill")
                .font(.system(size: 56))
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity)
                .accessibilityHidden(true)
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            // Once it is the page, the card has no edge.
            RoundedRectangle(cornerRadius: Self.screenCorner, style: .continuous)
                .fill(Color(uiColor: .secondarySystemBackground))
                .strokeBorder(.primary.opacity(0.14), lineWidth: 1)
                .padding(.top, -screenInsets.top)
                .padding(.bottom, -screenInsets.bottom)
                .opacity(isNaming ? 0 : 1)
                .animation(reduceMotion ? nil : .easeOut(duration: 0.3), value: isNaming)
        }
    }

    /// The last group has an edge, and hides the card while it covers it.
    private var lastPage: some View {
        let shape = UnevenRoundedRectangle(
            bottomTrailingRadius: Self.screenCorner, topTrailingRadius: Self.screenCorner, style: .continuous)
        return shape
            .fill(Color.pinkhaGround)
            .strokeBorder(.primary.opacity(0.14), lineWidth: 1)
            .compositingGroup()
            .shadow(color: .black.opacity(0.4), radius: 16)
            .ignoresSafeArea()
            .offset(x: -(pager.shownPosition - Double(pager.lastGroup)) * pageWidth)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}
