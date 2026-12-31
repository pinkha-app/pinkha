import Foundation
import simd

/// How the pot is lit while the app opens: out of the dark and back into it.
/// A ray goes round it from the left to the right, and the light of the room
/// comes up behind it and leaves before it. The end mirrors the beginning.
struct PotOpening: Equatable, Sendable {
    static let duration: Float = 2.8

    /// The light the pot has everywhere else.
    static let fullLight = PotOpening(rayDirection: [0, 0, 1], ray: 0, room: 1)

    /// Which way the ray comes from, seen from the pot.
    let rayDirection: SIMD3<Float>
    /// From 0 to 1, of the ray at its strongest.
    let ray: Float
    /// From 0 to 1, of the light the pot always has.
    let room: Float

    /// `share` goes from 0, the dark, to 1, the dark again.
    static func at(_ share: Float) -> PotOpening {
        // Behind the pot on the left, before it halfway, behind it on the right.
        let around = simd_mix(-2.6, 2.6, eased(share, from: 0, to: 1))
        // 0 at both ends, 1 halfway.
        let depth = 1 - abs(2 * min(max(share, 0), 1) - 1)
        let room = eased(depth, from: 0.42, to: 0.95)
        return PotOpening(
            rayDirection: simd_normalize([sin(around), 0.3, cos(around)]),
            // Before the pot, the ray adds to the room: it gives way to it.
            ray: eased(depth, from: 0, to: 0.2) * (1 - 0.75 * room),
            room: room)
    }

    private static func eased(_ value: Float, from low: Float, to high: Float) -> Float {
        let share = min(max((value - low) / (high - low), 0), 1)
        return share * share * (3 - 2 * share)
    }
}
