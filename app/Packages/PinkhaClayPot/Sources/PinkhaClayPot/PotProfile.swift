import Foundation
import simd

/// Half of the pot cut down its axis: one line that starts under the foot,
/// climbs the outside, rolls over the lip and comes down the inside.
/// Turned around the axis it gives a real wall, with a thickness.
///
/// `x` is the distance to the axis, `y` the height. The belly has radius 1.
struct PotProfile {
    enum Zone: Float {
        case underside = 0, foot, body, lip, inside
    }

    struct Sample {
        var point: SIMD2<Float>
        /// Position along the line, from 0 (under the foot) to 1 (inside, on the axis).
        var progress: Float
        var zone: Zone
        /// How much of the sky the clay sees here: 1 in the open, near 0 at the bottom.
        var openness: Float = 1
    }

    let samples: [Sample]
    /// Length of the line, in belly radii.
    let length: Float
    /// Where each zone starts along the line.
    private let starts: [Zone: Float]

    // Read off app/Pinkha.icon/Assets/bol.png, the lip at height 0.
    private static let outline: [(SIMD2<Float>, Zone)] = [
        ([0.000, -1.545], .underside), ([0.220, -1.547], .underside),
        ([0.380, -1.553], .underside), ([0.427, -1.573], .underside),
        ([0.448, -1.612], .foot), ([0.485, -1.632], .foot),
        ([0.532, -1.624], .foot), ([0.557, -1.592], .foot),
        ([0.563, -1.556], .foot), ([0.582, -1.520], .body),
        ([0.668, -1.455], .body), ([0.806, -1.325], .body),
        ([0.928, -1.130], .body), ([0.988, -0.930], .body),
        ([1.000, -0.740], .body), ([0.982, -0.510], .body),
        ([0.934, -0.350], .body), ([0.890, -0.248], .body),
        ([0.869, -0.186], .lip), ([0.879, -0.134], .lip),
        ([0.899, -0.088], .lip), ([0.899, -0.040], .lip),
        ([0.871, 0.000], .lip), ([0.815, 0.018], .lip),
        ([0.748, 0.004], .lip), ([0.692, -0.038], .lip),
        ([0.667, -0.096], .inside), ([0.677, -0.160], .inside),
        ([0.728, -0.250], .inside), ([0.815, -0.390], .inside),
        ([0.880, -0.560], .inside), ([0.898, -0.740], .inside),
        ([0.882, -0.940], .inside), ([0.812, -1.130], .inside),
        ([0.680, -1.290], .inside), ([0.470, -1.395], .inside),
        ([0.220, -1.436], .inside), ([0.000, -1.444], .inside),
    ]

    /// Half the height of the pot: moves its middle to the origin, so that it
    /// turns about itself and not about its lip.
    static let middle: Float = 0.807

    init(sampleCount: Int = 420) {
        let dense = Self.curve(stepsPerSegment: 48)
        var distances: [Float] = [0]
        distances.reserveCapacity(dense.count)
        for index in 1..<dense.count {
            distances.append(distances[index - 1]
                             + simd_distance(dense[index].0, dense[index - 1].0))
        }
        let total = distances[distances.count - 1]

        var cursor = 0
        var samples: [Sample] = []
        samples.reserveCapacity(sampleCount)
        for index in 0..<sampleCount {
            let progress = Float(index) / Float(sampleCount - 1)
            let target = progress * total
            while cursor < dense.count - 2, distances[cursor + 1] < target { cursor += 1 }
            let span = max(distances[cursor + 1] - distances[cursor], 1e-6)
            let mix = min(max((target - distances[cursor]) / span, 0), 1)
            var point = simd_mix(dense[cursor].0, dense[cursor + 1].0, [mix, mix])
            point.x = max(point.x, 0)
            samples.append(Sample(point: point, progress: progress, zone: dense[cursor].1))
        }
        self.length = total
        self.samples = Self.withOpenness(samples)
        self.starts = Dictionary(samples.map { ($0.zone, $0.progress) }, uniquingKeysWith: min)
    }

    /// Direction that points out of the clay at a sample.
    func outward(at index: Int) -> SIMD2<Float> {
        Self.outward(samples, at: index)
    }

    func start(of zone: Zone) -> Float { starts[zone] ?? 0 }

    private static func outward(_ samples: [Sample], at index: Int) -> SIMD2<Float> {
        let before = samples[max(index - 1, 0)].point
        let after = samples[min(index + 1, samples.count - 1)].point
        let along = after - before
        return simd_normalize(SIMD2(along.y, -along.x))
    }

    /// Centripetal Catmull-Rom: it passes through every point of the outline
    /// and does not overshoot where they get close together, on the foot.
    private static func curve(stepsPerSegment: Int) -> [(SIMD2<Float>, Zone)] {
        let shifted = outline.map { ($0.0 + SIMD2(0, middle), $0.1) }
        var result: [(SIMD2<Float>, Zone)] = []
        for index in 0..<(shifted.count - 1) {
            let p1 = shifted[index].0, p2 = shifted[index + 1].0
            // The line crosses the axis at both ends: its mirror continues it.
            let p0 = index > 0 ? shifted[index - 1].0 : SIMD2(-p2.x, p2.y)
            let p3 = index + 2 < shifted.count ? shifted[index + 2].0 : SIMD2(-p1.x, p1.y)
            let t1 = sqrt(simd_distance(p0, p1))
            let t2 = t1 + sqrt(simd_distance(p1, p2))
            let t3 = t2 + sqrt(simd_distance(p2, p3))
            for step in 0..<stepsPerSegment {
                let t = t1 + (t2 - t1) * Float(step) / Float(stepsPerSegment)
                let a1 = (p0 * (t1 - t) + p1 * t) / t1
                let a2 = (p1 * (t2 - t) + p2 * (t - t1)) / (t2 - t1)
                let a3 = (p2 * (t3 - t) + p3 * (t - t2)) / (t3 - t2)
                let b1 = (a1 * (t2 - t) + a2 * t) / t2
                let b2 = (a2 * (t3 - t) + a3 * (t - t1)) / (t3 - t1)
                result.append(((b1 * (t2 - t) + b2 * (t - t1)) / (t2 - t1), shifted[index].1))
            }
        }
        if let last = shifted.last { result.append(last) }
        return result
    }

    // MARK: Light that reaches the clay

    /// RealityKit has no bounced light: without this the inside would be as
    /// bright as the outside. For each height, rays leave the clay and we
    /// count those that get away.
    private static func withOpenness(_ samples: [Sample]) -> [Sample] {
        let wall = Wall(samples)
        let rays = cosineRays(count: 96)
        var result = samples
        for index in samples.indices {
            let normal2 = outward(samples, at: index)
            let normal = SIMD3<Float>(normal2.x, normal2.y, 0)
            let side = SIMD3<Float>(0, 0, 1)
            let up = simd_cross(normal, side)
            let origin = SIMD3<Float>(samples[index].point.x, samples[index].point.y, 0)
                + normal * 0.012
            var escaped: Float = 0
            for ray in rays {
                let direction = side * ray.x + up * ray.y + normal * ray.z
                if !wall.blocks(from: origin, towards: direction) { escaped += 1 }
            }
            result[index].openness = escaped / Float(rays.count)
        }
        return smoothed(result)
    }

    private static func smoothed(_ samples: [Sample]) -> [Sample] {
        var result = samples
        let reach = 5
        for index in samples.indices {
            let range = max(index - reach, 0)...min(index + reach, samples.count - 1)
            result[index].openness = range.reduce(0) { $0 + samples[$1].openness } / Float(range.count)
        }
        return result
    }

    private static func cosineRays(count: Int) -> [SIMD3<Float>] {
        (0..<count).map { index in
            let share = (Float(index) + 0.5) / Float(count)
            let angle = Float(index) * 2.399963
            let radius = sqrt(share)
            return [radius * cos(angle), radius * sin(angle), sqrt(1 - share)]
        }
    }

    /// Inner and outer radius of the clay at each height.
    private struct Wall {
        private let bottom: Float
        private let step: Float
        private var inner: [Float]
        private var outer: [Float]

        init(_ samples: [Sample]) {
            let heights = samples.map(\.point.y)
            bottom = heights.min() ?? 0
            let top = heights.max() ?? 1
            let count = 200
            step = (top - bottom) / Float(count - 1)
            inner = Array(repeating: 0, count: count)
            outer = Array(repeating: 0, count: count)
            let lowest = heights.firstIndex(of: bottom) ?? 0
            let highest = heights.firstIndex(of: top) ?? samples.count
            for index in 0..<(samples.count - 1) {
                let current = samples[index], next = samples[index + 1]
                let low = min(current.point.y, next.point.y)
                let high = max(current.point.y, next.point.y)
                let first = Int(((low - bottom) / step).rounded(.down))
                let last = min(Int(((high - bottom) / step).rounded(.up)), count - 1)
                for row in first...max(first, last) {
                    // The hollows are past the top of the lip, and before the
                    // edge the foot stands on.
                    if index >= highest || index < lowest {
                        inner[row] = max(inner[row], current.point.x)
                    } else {
                        outer[row] = max(outer[row], current.point.x)
                    }
                }
            }
        }

        func blocks(from origin: SIMD3<Float>, towards direction: SIMD3<Float>) -> Bool {
            let stride: Float = 0.022
            var point = origin
            for _ in 0..<110 {
                point += direction * stride
                let row = Int((point.y - bottom) / step)
                guard row >= 0, row < outer.count else { return false }
                let radius = simd_length(SIMD2(point.x, point.z))
                if radius > 1.05 { return false }
                if radius < outer[row], radius > inner[row] { return true }
            }
            return true
        }
    }
}
