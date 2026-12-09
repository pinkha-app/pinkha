import Testing
@testable import PinkhaDesignSystem

/// `CoverPreset` is the single catalogue of built-in covers. Before it, four
/// screens each held their own copy, and they drifted: the home cards never
/// learnt Nebula.
@Suite("Cover catalogue")
struct CoverCatalogTests {

    @Test("every preset is stored under a distinct cover.* identifier")
    func identifiersAreDistinct() {
        let ids = CoverPreset.all.map(\.id)
        #expect(Set(ids).count == ids.count)
        #expect(ids.allSatisfy { $0.hasPrefix("cover.") })
    }

    @Test("every preset has a name and at least two colours")
    func presetsAreComplete() {
        for preset in CoverPreset.all {
            #expect(!preset.name.isEmpty, "\(preset.id) has no name")
            #expect(preset.colors.count >= 2, "\(preset.id) is not a gradient")
        }
    }

    @Test("a stored identifier finds its preset back")
    func lookupRoundTrips() {
        for preset in CoverPreset.all {
            #expect(CoverPreset.named(preset.id) == preset)
        }
    }

    @Test("files, URLs and unknown identifiers are not presets")
    func nonPresetsAreRejected() {
        #expect(CoverPreset.named("photo.jpg") == nil)
        #expect(CoverPreset.named("https://example.com/c.png") == nil)
        #expect(CoverPreset.named("cover.unknown") == nil)
    }

    /// Identifiers already stored in users' libraries must keep resolving:
    /// renaming one would blank every cover that uses it.
    @Test("identifiers already in libraries still resolve")
    func storedIdentifiersSurvive() {
        for id in ["cover.nebula", "cover.aurora", "cover.forest",
                   "cover.sunset", "cover.ocean", "cover.clay"] {
            #expect(CoverPreset.named(id) != nil, "\(id) no longer resolves")
        }
    }

    @Test("only Nebula is starry")
    func onlyNebulaIsStarry() {
        #expect(CoverPreset.all.filter(\.starry) == [.nebula])
    }
}
