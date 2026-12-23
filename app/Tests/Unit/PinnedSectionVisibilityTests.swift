import Testing
@testable import LibraryFeature

@Suite("Library — when the Pinned section shows")
struct PinnedSectionVisibilityTests {

    @Test func showsWhenSomethingIsPinned() {
        #expect(LibraryView.showsPinnedSection(hasPinned: true, hiddenByUser: false))
    }

    @Test func theUserCanHideIt() {
        #expect(!LibraryView.showsPinnedSection(hasPinned: true, hiddenByUser: true))
    }

    @Test func nothingPinnedNothingToShow() {
        #expect(!LibraryView.showsPinnedSection(hasPinned: false, hiddenByUser: false))
    }
}
