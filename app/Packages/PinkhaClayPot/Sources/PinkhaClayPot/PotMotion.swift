import Foundation
import simd

/// How the pot moves, without a screen: the finger, what is left of its
/// speed, the slow turn, and the way to a side one asked for.
struct PotMotion: Equatable, Sendable {
    /// The angle of the app icon: the eye a little above the lip.
    static let home = simd_quatf(angle: 0.33, axis: [1, 0, 0])
    static let intoTheMouth = simd_quatf(angle: 1.05, axis: [1, 0, 0])
    static let underneath = simd_quatf(angle: -1.35, axis: [1, 0, 0])
    static let zoomRange: ClosedRange<Float> = 0.7...3.2

    private(set) var orientation = PotMotion.home
    private(set) var zoom: Float = 1
    /// False with Reduce Motion: the pot then moves only under the finger.
    var turnsByItself = true

    private var spin = SIMD2<Float>.zero
    private var held = false
    private var journey: Journey?

    private struct Journey: Equatable {
        var from: simd_quatf
        var to: simd_quatf
        var fromZoom: Float
        var elapsed: Float = 0
    }

    /// One turn in about forty seconds.
    private static let idleSpeed: Float = 0.16
    private static let friction: Float = 2.1
    private static let journeyDuration: Float = 0.55

    /// Whether the next image differs from this one.
    var isMoving: Bool {
        turnsByItself && !held || spin != .zero || journey != nil
    }

    var isHome: Bool { orientation == Self.home && zoom == 1 }

    mutating func hold() {
        held = true
        spin = .zero
        journey = nil
    }

    /// `angle` is in radians: rightwards, then downwards.
    mutating func drag(by angle: SIMD2<Float>) {
        orientation = simd_normalize(Self.turn(angle) * orientation)
    }

    /// `speed` is in radians per second.
    mutating func release(speed: SIMD2<Float>) {
        held = false
        guard turnsByItself else { return }
        let limit: Float = 14
        let size = simd_length(speed)
        spin = size > limit ? speed * (limit / size) : speed
    }

    mutating func scale(by factor: Float) {
        journey = nil
        zoom = min(max(zoom * factor, Self.zoomRange.lowerBound), Self.zoomRange.upperBound)
    }

    mutating func turnAroundItself(by angle: Float) {
        journey = nil
        orientation = simd_normalize(orientation * simd_quatf(angle: angle, axis: [0, 1, 0]))
    }

    mutating func goHome() { go(to: Self.home) }

    /// Shows a side of the pot, whole. Without a journey when nothing should
    /// move by itself.
    mutating func go(to target: simd_quatf) {
        spin = .zero
        guard turnsByItself else {
            orientation = target
            zoom = 1
            return
        }
        journey = Journey(from: orientation, to: target, fromZoom: zoom)
    }

    mutating func advance(by seconds: Float) {
        if var current = journey {
            current.elapsed = min(current.elapsed + seconds / Self.journeyDuration, 1)
            let done = current.elapsed == 1
            let eased = 1 - pow(1 - current.elapsed, 3)
            orientation = done ? current.to : simd_slerp(current.from, current.to, eased)
            zoom = done ? 1 : current.fromZoom + (1 - current.fromZoom) * eased
            journey = done ? nil : current
            return
        }
        guard !held else { return }
        if spin != .zero {
            orientation = simd_normalize(Self.turn(spin * seconds) * orientation)
            spin *= exp(-Self.friction * seconds)
            if simd_length(spin) < 0.02 { spin = .zero }
        }
        if turnsByItself {
            // The slow turn comes back as the finger's push dies.
            let share = 1 - min(simd_length(spin) / 1.5, 1)
            orientation = simd_normalize(
                orientation * simd_quatf(angle: Self.idleSpeed * share * seconds, axis: [0, 1, 0]))
        }
    }

    private static func turn(_ angle: SIMD2<Float>) -> simd_quatf {
        let size = simd_length(angle)
        guard size > 1e-6 else { return simd_quatf(ix: 0, iy: 0, iz: 0, r: 1) }
        return simd_quatf(angle: size, axis: [angle.y / size, angle.x / size, 0])
    }
}
