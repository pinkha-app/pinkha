import Foundation
import PinkhaDesignSystem
import Testing
@testable import RecentsFeature

@Suite("The Desk — from group to group")
struct GroupPagingTests {
    private func landing(
        from heading: Int, at position: Double, velocity: Double = 0, attracted: Bool = false, canCreate: Bool = true
    ) -> Int {
        GroupPaging.landing(
            heading: heading, position: position, velocity: velocity, count: 3, isAttracted: attracted,
            canCreate: canCreate)
    }

    @Test func aSlowReleaseGoesToTheNearestGroup() {
        #expect(landing(from: 0, at: 0.4) == 0)
        #expect(landing(from: 0, at: 0.6) == 1)
    }

    @Test func aThrowTakesThePageEvenShort() {
        #expect(landing(from: 0, at: 0.1, velocity: 2) == 1)
        #expect(landing(from: 1, at: 0.9, velocity: -2) == 0)
    }

    @Test func twoQuickThrowsGoTwoGroupsFurther() {
        #expect(landing(from: 1, at: 0.7, velocity: 2) == 2)
    }

    @Test func aGroupIsMadeOnlyPastTheNotch() {
        #expect(landing(from: 2, at: 2.6) == 2)
        #expect(landing(from: 2, at: 2.85, attracted: true) == 3)
        #expect(landing(from: 2, at: 2.5, velocity: 2) == 3, "thrown there")
        #expect(landing(from: 2, at: 2.85, velocity: -2, attracted: true) == 2, "thrown back")
        #expect(landing(from: 2, at: 2.9, attracted: true, canCreate: false) == 2)
    }

    @Test func theNotchHoldsALittleOnTheWayBack() {
        #expect(!GroupPaging.isAttracted(at: 0.79, already: false))
        #expect(GroupPaging.isAttracted(at: 0.79, already: true))
        #expect(!GroupPaging.isAttracted(at: 0.76, already: true))
    }

    @Test func thePageBrakesPastItsEnds() {
        #expect(GroupPaging.resisted(-1, last: 2, canCreate: true) == -0.3)
        #expect(GroupPaging.resisted(2.5, last: 2, canCreate: true) == 2.5)
        #expect(GroupPaging.resisted(3.5, last: 2, canCreate: true) == 3)
        #expect(abs(GroupPaging.resisted(3, last: 2, canCreate: false) - 2.3) < 0.0001)
    }

    @Test func thePageArrivesWithoutGoingPast() {
        let spring = PageSpring(from: 0, velocity: 0, to: 1, duration: 0.5)
        #expect(spring.position(after: 0) == 0)
        for step in 1...100 { #expect(spring.position(after: Double(step) / 100) <= 1) }
        #expect(spring.isAtRest(after: 1.2))
    }
}

@Suite("A word after an action")
@MainActor
struct BriefMessageTests {
    @Test func undoingRunsOnceAndTheMessageGoes() {
        let messages = BriefMessages()
        var undone = 0
        messages.show(BriefMessage("Done", systemImage: "xmark") { undone += 1 })
        messages.undoCurrent()
        messages.undoCurrent()
        #expect(undone == 1)
        #expect(messages.current == nil)
    }

    @Test func aMessageDoesNotTakeAwayTheOneThatReplacedIt() {
        let messages = BriefMessages()
        let first = BriefMessage("One", systemImage: "xmark")
        messages.show(first)
        messages.show(BriefMessage("Two", systemImage: "xmark"))
        messages.dismiss(first.id)
        #expect(messages.current?.text == "Two")
    }

    @Test func largeTextAndVoiceOverLeaveMoreTime() {
        let message = BriefMessage("Done", systemImage: "xmark") {}
        let usual = message.duration(isLargeText: false, isVoiceOverRunning: false)
        #expect(message.duration(isLargeText: true, isVoiceOverRunning: false) > usual)
        #expect(message.duration(isLargeText: false, isVoiceOverRunning: true) >= .seconds(15))
    }
}
