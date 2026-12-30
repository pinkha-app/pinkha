import PinkhaComposer
import Testing
@testable import Pinkha

/// The arrow keys of the Mac's sidebar (#636).
@Suite("Mac sidebar arrows")
struct MacSidebarArrowTests {
    private typealias Section = PinkhaCommands.Section

    @Test("Down and up follow the sidebar's order")
    func followsTheOrder() {
        #expect(Section.tab(1, from: .leaves, withRecents: true) == .recents)
        #expect(Section.tab(1, from: .recents, withRecents: true) == .books)
        #expect(Section.tab(-1, from: .books, withRecents: true) == .recents)
    }

    @Test("The arrows stop at both ends")
    func stopsAtBothEnds() {
        #expect(Section.tab(-1, from: .leaves, withRecents: true) == .leaves)
        #expect(Section.tab(1, from: .search, withRecents: true) == .search)
    }

    @Test("A hidden section is stepped over")
    func stepsOverAHiddenSection() {
        #expect(Section.tab(1, from: .leaves, withRecents: false) == .books)
        #expect(Section.tab(-1, from: .books, withRecents: false) == .leaves)
    }
}
