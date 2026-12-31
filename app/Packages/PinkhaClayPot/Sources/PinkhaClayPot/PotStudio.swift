import CoreGraphics
import Foundation
import Metal
import RealityKit
import simd

/// The pot, its light and the camera. The light stays with the viewer while
/// the pot turns: that is what makes the relief move under the eye.
@MainActor
final class PotStudio {
    struct Pose: Equatable, Sendable {
        var orientation = PotMotion.home
        var zoom: Float = 1
        var light = PotOpening.fullLight
        /// Width of the picture divided by its height.
        var aspect: Float = 1
        /// The widest shape the pot is framed for: a wider view frames it as
        /// this one would, instead of letting it grow with the width.
        var widestAspect: Float = 1
    }

    private let renderer: RealityRenderer
    private let pot: ModelEntity
    private let camera = PerspectiveCamera()
    private let sun = PotStudio.window()
    private let ray = DirectionalLight()

    nonisolated static let fieldOfView: Float = 24
    static let distance: Float = 6.2

    init(textureSide: Int) async throws {
        guard let device = MTLCreateSystemDefaultDevice() else { throw PotError.noGPU }
        let (mesh, clay, surroundings) = try await Task.detached(priority: .userInitiated) {
            let profile = PotProfile()
            return (PotMesh(profile: profile),
                    try PotClay.bake(profile: profile, side: textureSide, device: device),
                    try PotLight.surroundings())
        }.value
        try Task.checkCancellation()
        pot = ModelEntity(mesh: try mesh.resource(), materials: [try await clay.material()])

        renderer = try RealityRenderer()
        renderer.entities.append(pot)
        renderer.entities.append(sun)
        ray.light.color = .init(red: 1, green: 0.90, blue: 0.76, alpha: 1)
        ray.isEnabled = false
        renderer.entities.append(ray)
        renderer.entities.append(camera)
        renderer.activeCamera = camera
        renderer.lighting.resource = try await EnvironmentResource(
            equirectangular: surroundings)
        renderer.lighting.intensityExponent = PotLight.exposure
        renderer.cameraSettings.colorBackground = .color(CGColor(red: 0, green: 0, blue: 0, alpha: 0))
        renderer.cameraSettings.antialiasing = .multisample4X
        renderer.cameraSettings.isToneMappingEnabled = true

        camera.camera.near = 0.1
        camera.camera.far = 40
    }

    /// The tangent of half the vertical field of view. The camera's is
    /// vertical: on a tall screen the width decides.
    nonisolated static func verticalHalf(aspect: Float, widest: Float, zoom: Float) -> Float {
        tan(fieldOfView / 2 * .pi / 180) / min(aspect, widest) / zoom
    }

    /// An iPhone held upright.
    static let phoneAspect: Float = 0.46

    func draw(_ pose: Pose, into texture: MTLTexture,
              whenDone: @escaping @Sendable () -> Void) throws {
        pot.orientation = pose.orientation
        light(pose.light)
        let half = Self.verticalHalf(aspect: pose.aspect, widest: pose.widestAspect, zoom: pose.zoom)
        camera.camera.fieldOfViewInDegrees = atan(half) * 2 * 180 / .pi
        camera.position = [0, 0, Self.distance]

        let output = try RealityRenderer.CameraOutput(.singleProjection(colorTexture: texture))
        try renderer.updateAndRender(deltaTime: 0, cameraOutput: output,
                                     onComplete: { _ in whenDone() })
    }

    private func light(_ light: PotOpening) {
        ray.isEnabled = light.ray > 0
        ray.light.intensity = PotLight.ray * light.ray
        ray.look(at: .zero, from: light.rayDirection * 6, relativeTo: nil)
        sun.light.intensity = PotLight.sun * light.room
        renderer.lighting.intensityExponent = PotLight.exposure + log2(max(light.room, 1e-5))
    }

    /// The low sun of the icon, from the upper left. It alone casts shadows:
    /// the lip on the belly, and the edge of the mouth on the inside.
    private static func window() -> DirectionalLight {
        let light = DirectionalLight()
        light.light.color = .init(red: 1, green: 0.93, blue: 0.83, alpha: 1)
        light.light.intensity = PotLight.sun
        light.shadow = .init(shadowProjection: .automatic(maximumDistance: 12), depthBias: 2)
        light.look(at: .zero, from: [-4.6, 3.6, 2.5], relativeTo: nil)
        return light
    }
}

enum PotLight {
    static let sun: Float = 2150
    static let ray: Float = 5200
    static let exposure: Float = -0.45

    private struct Lamp {
        var direction: SIMD3<Float>
        /// Cosine of the half-width, then how soft its edge is.
        var reach: Float
        var softness: Float
        var colour: SIMD3<Float>
    }

    /// A dark studio: a tall soft window on the left, a thin one behind on the
    /// right so that the shaded side keeps its outline, a warm floor.
    static func surroundings(width: Int = 512) throws -> CGImage {
        let height = width / 2
        let lamps = [
            Lamp(direction: simd_normalize([-0.95, 0.42, 0.62]), reach: 0.93, softness: 0.05,
                 colour: [26, 24.5, 22]),
            Lamp(direction: simd_normalize([-1.0, -0.12, 0.50]), reach: 0.965, softness: 0.05,
                 colour: [15, 13.6, 11.8]),
            Lamp(direction: simd_normalize([-0.25, 1.0, 0.25]), reach: 0.86, softness: 0.16,
                 colour: [2.6, 2.4, 2.2]),
            Lamp(direction: simd_normalize([1.0, 0.25, -0.65]), reach: 0.93, softness: 0.06,
                 colour: [2.6, 1.9, 1.35]),
        ]
        var pixels = [Float16](repeating: 1, count: width * height * 4)
        for row in 0..<height {
            let polar = (Float(row) + 0.5) / Float(height) * .pi
            for column in 0..<width {
                let around = (Float(column) + 0.5) / Float(width) * 2 * .pi
                // The middle column of the picture looks towards -Z.
                let direction = SIMD3<Float>(-sin(polar) * sin(around), cos(polar), sin(polar) * cos(around))
                let up = direction.y * 0.5 + 0.5
                var light = simd_mix(SIMD3<Float>(0.44, 0.27, 0.15), SIMD3<Float>(0.24, 0.23, 0.23), [up, up, up])
                light *= 0.68 - 0.50 * direction.x
                for lamp in lamps {
                    let edge = (simd_dot(direction, lamp.direction) - lamp.reach) / lamp.softness
                    let share = min(max(edge + 0.5, 0), 1)
                    light += lamp.colour * share * share * (3 - 2 * share)
                }
                let at = (row * width + column) * 4
                pixels[at] = Float16(light.x)
                pixels[at + 1] = Float16(light.y)
                pixels[at + 2] = Float16(light.z)
            }
        }
        let data = pixels.withUnsafeBytes { Data($0) }
        let layout = CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue)
            .union(.floatComponents).union(.byteOrder16Little)
        guard let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB),
              let provider = CGDataProvider(data: data as CFData),
              let image = CGImage(width: width, height: height, bitsPerComponent: 16,
                                  bitsPerPixel: 64, bytesPerRow: width * 8, space: space,
                                  bitmapInfo: layout, provider: provider, decode: nil,
                                  shouldInterpolate: true, intent: .defaultIntent)
        else { throw PotError.clayNotBaked }
        return image
    }
}
