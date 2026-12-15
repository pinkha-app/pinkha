import Testing
@testable import SearchFeature

@Suite("Search — what makes the results refresh")
struct SearchRefreshKeyTests {

    @Test func aNewLibraryStateRefreshesTheSameQuery() {
        #expect(SearchRefreshKey(query: "tarte", generation: 1)
                != SearchRefreshKey(query: "tarte", generation: 2))
    }

    @Test func nothingChangedNothingRefreshes() {
        #expect(SearchRefreshKey(query: "tarte", generation: 1)
                == SearchRefreshKey(query: "tarte", generation: 1))
    }
}
