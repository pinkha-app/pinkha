import Foundation
import Testing
import simd
@testable import PinkhaClayPot

@Suite("Clay pot — shape")
struct ClayPotShapeTests {
    private let profile = PotProfile()

    @Test func theWallHasAThicknessAllTheWayUp() {
        // At each height of the hollow, the outside is further out than the inside.
        let inside = profile.samples.filter { $0.zone == .inside }
        let outside = profile.samples.filter { $0.zone == .body || $0.zone == .lip }
        for sample in inside where sample.point.x > 0.5 {
            let radius = outside.filter { abs($0.point.y - sample.point.y) < 0.02 }.map(\.point.x).max()
            guard let radius else { continue }
            #expect(radius - sample.point.x > 0.05, "thin at \(sample.point.y)")
        }
    }

    @Test func theLineClosesOnTheAxisAndNeverCrossesIt() {
        #expect(profile.samples.first?.point.x == 0)
        #expect(abs(profile.samples.last?.point.x ?? 1) < 0.001)
        #expect(profile.samples.allSatisfy { $0.point.x >= 0 })
    }

    @Test func lightReachesTheBellyMoreThanTheBottomOfThePot() throws {
        let belly = try #require(profile.samples.first { $0.zone == .body && $0.point.x > 0.99 })
        let bottom = try #require(profile.samples.last)
        #expect(belly.openness > 0.9)
        #expect(bottom.openness > 0.02 && bottom.openness < 0.5)
    }

    @Test func normalsPointOutOfTheClayAndTheSeamCloses() {
        let mesh = PotMesh(profile: profile, slices: 48)
        let rows = profile.samples.count
        for (row, sample) in profile.samples.enumerated() where sample.point.x > 0.05 {
            let outward = profile.outward(at: row)
            #expect(simd_dot(mesh.normals[row], [outward.x, outward.y, 0]) > 0.8)
            #expect(simd_distance(mesh.positions[row], mesh.positions[48 * rows + row]) < 0.001)
            #expect(simd_dot(mesh.normals[row], mesh.normals[48 * rows + row]) > 0.999)
        }
    }
}

@Suite("Clay pot — hands")
struct ClayPotMotionTests {
    @Test func turnsByItselfAndStopsWithReduceMotion() {
        var motion = PotMotion()
        #expect(motion.isMoving)
        motion.advance(by: 0.5)
        #expect(motion.orientation != PotMotion.home)

        var still = PotMotion()
        still.turnsByItself = false
        still.release(speed: [5, 0])
        #expect(!still.isMoving)
        still.advance(by: 0.5)
        #expect(still.isHome)
    }

    @Test func theFingerHoldsItThenItsPushDies() {
        var motion = PotMotion()
        motion.hold()
        #expect(!motion.isMoving)
        motion.release(speed: [4, 0])
        let before = motion.orientation
        motion.advance(by: 0.1)
        let first = simd_length((motion.orientation * before.inverse).imag)
        for _ in 0..<60 { motion.advance(by: 0.1) }
        let late = motion.orientation
        motion.advance(by: 0.1)
        #expect(first > 0.1)
        #expect(simd_length((motion.orientation * late.inverse).imag) < 0.02)
    }

    @Test func aFingerGoingRightBringsTheFrontToTheRight() {
        var motion = PotMotion()
        motion.go(to: simd_quatf(ix: 0, iy: 0, iz: 0, r: 1))
        for _ in 0..<20 { motion.advance(by: 0.1) }
        motion.hold()
        let front = motion.orientation.inverse.act([0, 0, 1])
        motion.drag(by: [0.3, 0])
        #expect(motion.orientation.act(front).x > 0.2)
        motion.drag(by: [0, 0.3])
        #expect(motion.orientation.act(front).y < -0.2)
    }

    @Test func zoomStaysInRangeAndADoubleTapPutsEverythingBack() {
        var motion = PotMotion()
        motion.scale(by: 100)
        #expect(motion.zoom == PotMotion.zoomRange.upperBound)
        motion.scale(by: 0.001)
        #expect(motion.zoom == PotMotion.zoomRange.lowerBound)
        motion.drag(by: [1, 2])
        motion.goHome()
        motion.advance(by: 10)
        #expect(motion.isHome)
    }

    @Test func withReduceMotionADoubleTapPutsItBackAtOnce() {
        var motion = PotMotion()
        motion.turnsByItself = false
        motion.drag(by: [1, 2])
        motion.goHome()
        #expect(motion.isHome && !motion.isMoving)
    }
}

@Suite("Clay pot — out of the dark and back")
struct ClayPotOpeningTests {
    @Test func beginsAndEndsInTheDark() {
        for share: Float in [0, 1] {
            #expect(PotOpening.at(share).ray == 0 && PotOpening.at(share).room == 0)
        }
        #expect(PotOpening.at(0.5).room == 1, "the pot is seen whole halfway")
    }

    @Test func theRayGoesFromTheLeftToTheRightAcrossTheFront() {
        #expect(PotOpening.at(0.2).rayDirection.x < 0)
        #expect(PotOpening.at(0.5).rayDirection.z > 0.9)
        #expect(PotOpening.at(0.8).rayDirection.x > 0)
    }

    @Test func theEndMirrorsTheBeginning() {
        for share in stride(from: Float(0), through: 0.5, by: 0.05) {
            let going = PotOpening.at(share), leaving = PotOpening.at(1 - share)
            #expect(abs(going.ray - leaving.ray) < 1e-3)
            #expect(abs(going.room - leaving.room) < 1e-3)
            #expect(abs(going.rayDirection.x + leaving.rayDirection.x) < 1e-3)
        }
    }

    @Test func theRayIsAloneFirstAndLast() {
        for share: Float in [0.15, 0.85] {
            #expect(PotOpening.at(share).ray > 0.5 && PotOpening.at(share).room == 0)
        }
    }
}

@Suite("Framing of the pot")
struct ClayPotFramingTests {
    /// The pot's width as a share of the view's height.
    private func size(aspect: Float, widest: Float) -> Float {
        1 / PotStudio.verticalHalf(aspect: aspect, widest: widest, zoom: 1)
    }

    @Test("in a Mac window the pot is as tall as on the iPhone")
    func likeThePhone() {
        let phone = PotStudio.phoneAspect
        #expect(size(aspect: 0.7, widest: phone) == size(aspect: phone, widest: 1))
        #expect(size(aspect: 1.6, widest: phone) == size(aspect: phone, widest: 1))
        // Narrower than a phone, the width decides again.
        #expect(size(aspect: 0.3, widest: phone) < size(aspect: phone, widest: phone))
    }
}
