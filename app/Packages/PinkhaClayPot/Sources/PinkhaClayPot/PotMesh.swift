import Foundation
import RealityKit
import simd

/// The profile turned around the axis, with what the potter's hands leave:
/// it is not quite round, and the fingers leave rings as the wall climbs.
struct PotMesh {
    private(set) var positions: [SIMD3<Float>] = []
    private(set) var normals: [SIMD3<Float>] = []
    private(set) var tangents: [SIMD3<Float>] = []
    private(set) var bitangents: [SIMD3<Float>] = []
    private(set) var textureCoordinates: [SIMD2<Float>] = []
    private(set) var triangles: [UInt32] = []

    init(profile: PotProfile, slices: Int = 192) {
        let rows = profile.samples.count
        let outward = (0..<rows).map { profile.outward(at: $0) }

        let vertices = (slices + 1) * rows
        positions.reserveCapacity(vertices)
        normals.reserveCapacity(vertices)
        tangents.reserveCapacity(vertices)
        bitangents.reserveCapacity(vertices)
        textureCoordinates.reserveCapacity(vertices)
        triangles.reserveCapacity(slices * (rows - 1) * 6)

        // The first and last column share a place, not a texture coordinate.
        for column in 0...slices {
            let turn = Float(column) / Float(slices)
            for row in 0..<rows {
                positions.append(Self.point(profile, outward, row: row, turn: turn))
                textureCoordinates.append([turn, 1 - profile.samples[row].progress])
            }
        }

        for column in 0...slices {
            // Past the seam, the neighbour is on the other side of it.
            let nextColumn = column == slices ? 1 : column + 1
            let previousColumn = column == 0 ? slices - 1 : column - 1
            let turn = Float(column) / Float(slices)
            let angle = turn * 2 * .pi
            for row in 0..<rows {
                let around = SIMD3<Float>(-sin(angle), 0, cos(angle))
                let before = positions[column * rows + max(row - 1, 0)]
                let after = positions[column * rows + min(row + 1, rows - 1)]
                let along = simd_normalize(after - before)
                var sideways = positions[nextColumn * rows + row] - positions[previousColumn * rows + row]
                // On the axis a slice has no width: any direction around will do.
                sideways = simd_length(sideways) > 1e-5 ? simd_normalize(sideways) : around
                let normal = simd_normalize(simd_cross(along, sideways))
                normals.append(normal)
                tangents.append(sideways)
                bitangents.append(along)
            }
        }

        for column in 0..<slices {
            for row in 0..<(rows - 1) {
                let a = UInt32(column * rows + row)
                let b = a + UInt32(rows)
                triangles += [a, a + 1, b, b, a + 1, b + 1]
            }
        }
    }

    @MainActor
    func resource() throws -> MeshResource {
        var descriptor = MeshDescriptor(name: "clay-pot")
        descriptor.positions = MeshBuffer(positions)
        descriptor.normals = MeshBuffer(normals)
        descriptor.tangents = MeshBuffer(tangents)
        descriptor.bitangents = MeshBuffer(bitangents)
        descriptor.textureCoordinates = MeshBuffer(textureCoordinates)
        descriptor.primitives = .triangles(triangles)
        return try MeshResource.generate(from: [descriptor])
    }

    private static func point(_ profile: PotProfile, _ outward: [SIMD2<Float>],
                              row: Int, turn: Float) -> SIMD3<Float> {
        let sample = profile.samples[row]
        let angle = turn * 2 * .pi
        let flat = sample.point + outward[row] * rings(sample, profile, turn: turn)
        let round = 1 + 0.0045 * sin(2 * angle + 0.7) + 0.0025 * sin(3 * angle + 2.1 + sample.point.y)
        let radius = max(flat.x, 0) * round
        let tilt = 0.006 * sin(angle + 1.3) * sample.point.x
        return [radius * cos(angle), flat.y + tilt, radius * sin(angle)]
    }

    /// One groove that climbs as the wheel turns: a whole number of rings per
    /// turn, so that the seam closes.
    private static func rings(_ sample: PotProfile.Sample, _ profile: PotProfile, turn: Float) -> Float {
        let strength: Float
        switch sample.zone {
        case .body: strength = 0.0013
        case .inside: strength = 0.0055
        case .underside, .foot, .lip: return 0
        }
        let start = profile.start(of: sample.zone)
        let end = sample.zone == .body ? profile.start(of: .lip) : 1
        let share = (sample.progress - start) / (end - start)
        let fade = smooth(share / 0.12) * smooth((1 - share) / 0.16)
        let travelled = sample.progress * profile.length
        let phase = 2 * Float.pi * (travelled / 0.105 + turn)
            + 1.4 * sin(travelled * 4.3) + 0.8 * sin(travelled * 9.1 + 1)
        let uneven = 0.62 + 0.38 * sin(travelled * 6.1 + 2 * .pi * turn + 0.4)
        return strength * fade * uneven * sin(phase)
    }

    private static func smooth(_ value: Float) -> Float {
        let clamped = min(max(value, 0), 1)
        return clamped * clamped * (3 - 2 * clamped)
    }
}
