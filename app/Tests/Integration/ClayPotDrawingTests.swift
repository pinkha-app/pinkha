import Metal
import Testing
import UIKit
@testable import PinkhaClayPot

/// The pot against the real renderer: what it draws, and when it stops.
@MainActor
@Suite("Clay pot — drawing", .serialized)
struct ClayPotDrawingTests {
    private func surface() async throws -> (PotSurface, UIWindow) {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        let surface = PotSurface(frame: window.bounds)
        window.addSubview(surface)
        window.isHidden = false
        surface.present(try await PotStudio(textureSide: 256))
        return (surface, window)
    }

    private func settle(_ seconds: Double) async throws {
        try await Task.sleep(for: .seconds(seconds))
    }

    /// Images come at the pace the machine allows: a busy one draws few in a
    /// second, so what is awaited is the state, not a duration.
    private func reaches(_ state: () -> Bool) async throws -> Bool {
        for _ in 0..<300 where !state() { try await settle(0.1) }
        return state()
    }

    @Test func drawsThePotAndLeavesTheRestTransparent() async throws {
        let studio = try await PotStudio(textureSide: 256)
        let side = 128
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm_srgb, width: side, height: side, mipmapped: false)
        descriptor.usage = [.renderTarget, .shaderRead]
        descriptor.storageMode = .shared
        let texture = try #require(MTLCreateSystemDefaultDevice()?.makeTexture(descriptor: descriptor))
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            do { try studio.draw(.init(), into: texture) { done.resume() } } catch {
                Issue.record(error)
                done.resume()
            }
        }
        var bytes = [UInt8](repeating: 0, count: side * side * 4)
        texture.getBytes(&bytes, bytesPerRow: side * 4, from: MTLRegionMake2D(0, 0, side, side), mipmapLevel: 0)
        func pixel(_ x: Int, _ y: Int) -> ArraySlice<UInt8> { bytes[(y * side + x) * 4..<(y * side + x) * 4 + 4] }
        #expect(pixel(1, 1).last == 0)
        let belly = Array(pixel(side / 2, side * 5 / 8))
        #expect(belly[3] == 255)
        #expect(belly[2] > belly[0], "terracotta is redder than it is blue: \(belly)")
    }

    @Test func drawsNothingWhileHidden() async throws {
        let (surface, window) = try await surface()
        defer { window.isHidden = true }
        surface.isShown = true
        #expect(try await reaches { surface.drawnImages > 3 })

        surface.isShown = false
        let drawn = surface.drawnImages
        try await settle(0.5)
        #expect(surface.drawnImages == drawn)
        #expect(!surface.isDrawing)

        surface.isShown = true
        surface.removeFromSuperview()
        #expect(!surface.isDrawing)
    }

    @Test func aStillPotAsksForNoImage() async throws {
        let (surface, window) = try await surface()
        defer { window.isHidden = true }
        surface.reducesMotion = true
        surface.isShown = true
        #expect(try await reaches { surface.drawnImages > 0 && !surface.isDrawing })

        let drawn = surface.drawnImages
        surface.move { $0.turnAroundItself(by: 0.5) }
        #expect(try await reaches { surface.drawnImages > drawn && !surface.isDrawing })
    }

    @Test func theLightPassesOnceAndTheDarkDrawsNothing() async throws {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        defer { window.isHidden = true }
        let surface = PotSurface(frame: window.bounds)
        window.addSubview(surface)
        window.isHidden = false
        surface.reducesMotion = true
        var told: [String] = []
        surface.open(whenItBegins: { told.append("begins") }, whenDarkAgain: { told.append("dark again") })
        surface.present(try await PotStudio(textureSide: 256))
        surface.isShown = true

        _ = try await reaches { told.count == 2 }
        #expect(told == ["begins", "dark again"])
        #expect(try await reaches { !surface.isDrawing })
    }
}
