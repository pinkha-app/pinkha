import Foundation
import simd

/// The pot coming out of the dark: a ray goes round it from the left to the
/// right, and the light of the room stays where the ray has passed.
struct PotDawn: Equatable, Sendable {
    static let duration: Float = 1.6

    /// Which way the ray comes from, seen from the pot.
    let rayDirection: SIMD3<Float>
    /// From 0 to 1, of the ray at its strongest.
    let ray: Float
    /// From 0 to 1, of the light the pot always has.
    let room: Float

    /// `share` goes from 0, the dark, to 1, the pot as it always is.
    init(at share: Float) {
        // Behind the pot on the left, before it halfway, behind it on the right.
        let around = simd_mix(-2.6, 2.4, Self.smooth(share, from: 0, to: 0.92))
        rayDirection = simd_normalize([sin(around), 0.3, cos(around)])
        ray = Self.smooth(share, from: 0, to: 0.12) * (1 - Self.smooth(share, from: 0.7, to: 0.95))
        room = Self.smooth(share, from: 0.38, to: 1)
    }

    private static func smooth(_ value: Float, from low: Float, to high: Float) -> Float {
        let share = min(max((value - low) / (high - low), 0), 1)
        return share * share * (3 - 2 * share)
    }
}
