import Testing
@testable import LeafFeature

@Suite("The delay before a leaf locks while it is read")
struct QuietSpellTests {
    private let start = ContinuousClock.now
    private func at(_ milliseconds: Int) -> ContinuousClock.Instant { start + .milliseconds(milliseconds) }

    @Test("nothing happens: the delay runs once, whole")
    func undisturbed() {
        let quiet = QuietSpell(since: start)
        #expect(quiet.left(of: .milliseconds(500), at: at(0)) == .milliseconds(500))
        #expect(quiet.left(of: .milliseconds(500), at: at(499)) == .milliseconds(1))
        #expect(quiet.left(of: .milliseconds(500), at: at(500)) == .zero)
    }

    @Test("a touch, even just before the end, gives the whole delay again")
    func aTouchStartsAgain() {
        var quiet = QuietSpell(since: start)
        quiet.broken(at: at(480))
        #expect(quiet.left(of: .milliseconds(500), at: at(500)) == .milliseconds(480))
        #expect(quiet.left(of: .milliseconds(500), at: at(980)) == .zero)
    }

    @Test("an older touch does not shorten the wait")
    func anOldTouchCountsForNothing() {
        var quiet = QuietSpell(since: at(300))
        quiet.broken(at: at(100))
        #expect(quiet.left(of: .milliseconds(500), at: at(300)) == .milliseconds(500))
    }
}
