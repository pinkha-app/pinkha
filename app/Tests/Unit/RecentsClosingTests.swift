import Foundation
import PinkhaFFI
import Testing
@testable import PinkhaCore

@Suite("Recents: when cards close by themselves")
struct RecentsClosingTests {
    private var paris: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Paris") ?? .current
        return calendar
    }

    private func instant(_ text: String) throws -> Date {
        try Date(text, strategy: .iso8601)
    }

    @Test func nothingClosesByDefault() {
        #expect(RecentsClosing().rule() == nil)
    }

    /// The instant goes to Rust with its time zone: in winter, 4:55 in Paris
    /// is 3:55 for everyone.
    @Test func aSetTimeIsTheLastPassageOfTheClock() throws {
        var closing = RecentsClosing()
        closing.mode = .together
        let evening = closing.rule(now: try instant("2026-12-30T20:00:00Z"), calendar: paris)
        #expect(evening == .openedBefore(instant: "2026-12-30T03:55:00Z"))
        let night = closing.rule(now: try instant("2026-12-30T02:00:00Z"), calendar: paris)
        #expect(night == .openedBefore(instant: "2026-12-29T03:55:00Z"))
    }

    @Test func eachWayHasItsOwnDelay() {
        var closing = RecentsClosing()
        closing.togetherDelay = 90
        closing.oneByOneDelay = 0
        closing.mode = .together
        closing.trigger = .afterLastOpened
        #expect(closing.rule() == .allIdle(seconds: 90))
        closing.trigger = .afterFirstOpened
        #expect(closing.rule() == .allAged(seconds: 90))
        closing.mode = .oneByOne
        #expect(closing.rule() == .eachIdle(seconds: 1))
    }

    @Test func aDelayIsNamedInItsLargestUnit() {
        var english = Calendar(identifier: .gregorian)
        english.locale = Locale(identifier: "en_US")
        let names = [3_600, 5 * 86_400, 60 * 86_400, 365 * 86_400, 3_725]
            .map { RecentsClosing.name(ofDelay: $0, calendar: english) }
        #expect(names == ["1 hour", "5 days", "2 months", "1 year", "1 hour, 2 minutes, 5 seconds"])
    }

    @Test func theTimeOfDaySurvivesThePicker() {
        var closing = RecentsClosing()
        closing.minuteOfDay = 23 * 60 + 7
        closing.time = closing.time
        #expect(closing.minuteOfDay == 23 * 60 + 7)
    }
}
