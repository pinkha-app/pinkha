import Foundation

/// A page coming to rest, known at every instant.
///
/// A spring without a bounce, computed here rather than left to SwiftUI: an
/// animation has already arrived, for the code, the moment it starts. This
/// one says at each frame where the page is and how fast it goes, so a finger
/// catches it in flight and it leaves again from there.
struct PageSpring: Equatable {
    let target: Double
    private let gap: Double
    private let pull: Double
    private let stiffness: Double

    /// `duration` is what `Animation.spring(duration:bounce: 0)` means by it.
    init(from position: Double, velocity: Double, to target: Double, duration: Double) {
        self.target = target
        stiffness = 2 * .pi / max(duration, 0.01)
        gap = position - target
        pull = velocity + stiffness * gap
    }

    func position(after time: Double) -> Double {
        target + (gap + pull * time) * exp(-stiffness * time)
    }

    func velocity(after time: Double) -> Double {
        (pull - stiffness * (gap + pull * time)) * exp(-stiffness * time)
    }

    /// Within a third of a point on the width of an iPhone.
    func isAtRest(after time: Double) -> Bool {
        abs(position(after: time) - target) < 0.0008 && abs(velocity(after: time)) < 0.01
    }
}

/// Where a page let go of comes to rest, among groups laid side by side.
/// Positions are ranks: 2.4 is 40 % of the way from group 2 to group 3.
enum GroupPaging {
    /// In pages per second: beyond it, even a short gesture takes the page.
    static let flick: Double = 0.7
    /// Seconds of the throw that count towards making a group.
    static let carry: Double = 0.2

    /// The notch of the new group. Past it, the group comes by itself; on the
    /// way back it holds a little longer, so as not to tremble at the limit.
    static let catchingPull = 0.8
    static let lettingGoPull = 0.77

    /// `pull`: at 0 the last group covers everything, at 1 it is gone.
    static func isAttracted(at pull: Double, already: Bool) -> Bool {
        pull >= (already ? lettingGoPull : catchingPull)
    }

    /// - Parameters:
    ///   - heading: where the page was, or was going, when the finger took
    ///     it: two quick throws go two groups further.
    ///   - velocity: in pages per second, positive towards the next group.
    ///   - canCreate: pulling past the last group makes one, and the rank
    ///     returned is then `count`.
    static func landing(
        heading: Int, position: Double, velocity: Double, count: Int, isAttracted: Bool = false, canCreate: Bool
    ) -> Int {
        let last = max(0, count - 1)
        if canCreate, position > Double(last) {
            guard velocity > -flick else { return last }
            let pull = position - Double(last)
            let isThrownThere = pull >= 0.3 && pull + velocity * carry >= catchingPull
            return isAttracted || isThrownThere ? last + 1 : last
        }
        let chosen: Int
        if velocity > flick {
            chosen = max(heading + 1, Int(position.rounded(.up)))
        } else if velocity < -flick {
            chosen = min(heading - 1, Int(position.rounded(.down)))
        } else {
            chosen = Int(position.rounded())
        }
        return min(max(chosen, 0), last)
    }

    /// How much of the finger's move the page follows once past an end.
    static let resistance = 0.3

    /// Past an end the page brakes instead of fleeing. Past the last group,
    /// only when no group can be made there.
    static func resisted(_ position: Double, last: Int, canCreate: Bool) -> Double {
        if position < 0 { return position * resistance }
        let last = Double(last)
        guard position > last else { return position }
        return canCreate ? min(position, last + 1) : last + (position - last) * resistance
    }
}
