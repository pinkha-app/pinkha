import CoreGraphics
import Foundation
import Metal
import RealityKit

enum PotError: Error {
    case noGPU
    case clayNotBaked
}

/// The pictures that dress the pot, baked once from `PotClayShader`.
struct PotClay: @unchecked Sendable {
    let colour: CGImage
    let normal: CGImage
    let roughness: CGImage
    let openness: CGImage
    let burnish: CGImage

    private struct Settings {
        var width: UInt32
        var height: UInt32
        var ringCount: UInt32
        var length: Float
    }

    static func bake(profile: PotProfile, side: Int, device: MTLDevice) throws -> PotClay {
        let pixels = side * side
        let rings = profile.samples.map {
            SIMD4<Float>($0.point.x, $0.point.y, $0.openness, $0.zone.rawValue)
        }
        var settings = Settings(width: UInt32(side), height: UInt32(side),
                                ringCount: UInt32(rings.count), length: profile.length)

        let library = try device.makeLibrary(source: PotClayShader.source, options: nil)
        guard let function = library.makeFunction(name: "bake"),
              let queue = device.makeCommandQueue(),
              let commands = queue.makeCommandBuffer(),
              let encoder = commands.makeComputeCommandEncoder(),
              let ringBuffer = device.makeBuffer(bytes: rings, length: MemoryLayout<SIMD4<Float>>.stride * rings.count),
              let colour = device.makeBuffer(length: pixels * 4, options: .storageModeShared),
              let normal = device.makeBuffer(length: pixels * 4, options: .storageModeShared),
              let roughness = device.makeBuffer(length: pixels, options: .storageModeShared),
              let openness = device.makeBuffer(length: pixels, options: .storageModeShared),
              let burnish = device.makeBuffer(length: pixels, options: .storageModeShared)
        else { throw PotError.noGPU }

        let pipeline = try device.makeComputePipelineState(function: function)
        encoder.setComputePipelineState(pipeline)
        encoder.setBuffer(ringBuffer, offset: 0, index: 0)
        encoder.setBytes(&settings, length: MemoryLayout<Settings>.stride, index: 1)
        for (index, buffer) in [colour, normal, roughness, openness, burnish].enumerated() {
            encoder.setBuffer(buffer, offset: 0, index: index + 2)
        }
        let width = pipeline.threadExecutionWidth
        encoder.dispatchThreads(
            MTLSize(width: side, height: side, depth: 1),
            threadsPerThreadgroup: MTLSize(width: width,
                                           height: pipeline.maxTotalThreadsPerThreadgroup / width,
                                           depth: 1))
        encoder.endEncoding()
        commands.commit()
        commands.waitUntilCompleted()
        if let error = commands.error { throw error }

        return PotClay(
            colour: try image(colour, side: side, channels: 4, space: CGColorSpace(name: CGColorSpace.sRGB)),
            normal: try image(normal, side: side, channels: 4, space: CGColorSpace(name: CGColorSpace.linearSRGB)),
            roughness: try image(roughness, side: side, channels: 1, space: CGColorSpace(name: CGColorSpace.linearGray)),
            openness: try image(openness, side: side, channels: 1, space: CGColorSpace(name: CGColorSpace.linearGray)),
            burnish: try image(burnish, side: side, channels: 1, space: CGColorSpace(name: CGColorSpace.linearGray)))
    }

    private static func image(_ buffer: MTLBuffer, side: Int, channels: Int,
                              space: CGColorSpace?) throws -> CGImage {
        let data = Data(bytes: buffer.contents(), count: side * side * channels)
        let alpha: CGImageAlphaInfo = channels == 4 ? .noneSkipLast : .none
        guard let space, let provider = CGDataProvider(data: data as CFData),
              let image = CGImage(width: side, height: side, bitsPerComponent: 8,
                                  bitsPerPixel: 8 * channels, bytesPerRow: side * channels,
                                  space: space, bitmapInfo: CGBitmapInfo(rawValue: alpha.rawValue),
                                  provider: provider, decode: nil,
                                  shouldInterpolate: false, intent: .defaultIntent)
        else { throw PotError.clayNotBaked }
        return image
    }

    @MainActor
    func material() async throws -> PhysicallyBasedMaterial {
        async let colour = TextureResource(image: colour, options: .init(semantic: .color))
        async let normal = TextureResource(image: normal, options: .init(semantic: .normal))
        async let roughness = TextureResource(image: roughness, options: .init(semantic: .raw))
        async let openness = TextureResource(image: openness, options: .init(semantic: .raw))
        async let burnish = TextureResource(image: burnish, options: .init(semantic: .raw))
        var material = PhysicallyBasedMaterial()
        material.baseColor = .init(texture: Self.wrapped(try await colour))
        material.normal = .init(texture: Self.wrapped(try await normal))
        material.roughness = .init(scale: 1, texture: Self.wrapped(try await roughness))
        material.ambientOcclusion = .init(texture: Self.wrapped(try await openness))
        material.clearcoat = .init(scale: 1, texture: Self.wrapped(try await burnish))
        material.clearcoatRoughness = .init(floatLiteral: 0.26)
        material.metallic = .init(floatLiteral: 0)
        material.specular = .init(floatLiteral: 0.55)
        return material
    }

    /// Around the pot the picture closes on itself; from the foot to the
    /// inside it does not, and repeating it there would leave a pale dot at
    /// the bottom of the pot.
    @MainActor
    private static func wrapped(_ resource: TextureResource) -> MaterialParameters.Texture {
        let sampler = MTLSamplerDescriptor()
        sampler.sAddressMode = .repeat
        sampler.tAddressMode = .clampToEdge
        sampler.minFilter = .linear
        sampler.magFilter = .linear
        sampler.mipFilter = .linear
        sampler.maxAnisotropy = 8
        return .init(resource, sampler: .init(sampler))
    }
}
