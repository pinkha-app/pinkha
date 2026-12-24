import Testing
@testable import LibraryFeature

@Suite("Library path")
struct LibraryRouteTests {
    @Test("a page is never stacked on itself")
    func collapsesRepeats() {
        let path: [LibraryRoute] = [.shelf("a"), .shelf("a"), .leaf("a"), .leaf("a"), .leaf("a")]
        #expect(path.withoutRepeats == [.shelf("a"), .leaf("a")])
    }

    @Test("coming back to a page through another one is kept")
    func keepsReturns() {
        let path: [LibraryRoute] = [.leaf("a"), .leaf("b"), .leaf("a")]
        #expect(path.withoutRepeats == path)
        #expect([LibraryRoute]().withoutRepeats.isEmpty)
    }
}
