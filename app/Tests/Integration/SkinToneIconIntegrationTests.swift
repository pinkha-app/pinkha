import Testing
import Foundation
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

// A skin-toned icon picked in the catalogue goes through the real view model
// and the real FFI, and comes back from SQLite exactly as picked.

@MainActor
@Suite("Skin-toned icons — picked, saved, reloaded")
struct SkinToneIconIntegrationTests {

    private func makeAPI() throws -> (PinkhaApi, String, URL) {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_tone_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: url.path)
        return (api, try api.createLeaf(title: "Team"), url)
    }

    private func cleanup(_ url: URL) {
        for suffix in ["", "-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: url.path + suffix)
        }
    }

    @Test(arguments: [("👋", SkinTone.medium), ("🧑‍🤝‍🧑", SkinTone.dark), ("🙋‍♀️", SkinTone.mediumLight)])
    func aTonedIconSurvivesSaveAndReload(base: String, tone: SkinTone) throws {
        let (api, leafId, url) = try makeAPI(); defer { cleanup(url) }
        let family = try #require(IconCatalog.toneFamily(of: base))
        let picked = family.variant(tone)
        #expect(picked != base)

        let vm = LeafViewModel(leafId: leafId, api: api)
        vm.load()
        vm.saveIcon(picked)
        #expect(vm.errorMessage == nil)

        let reopened = LeafViewModel(leafId: leafId, api: api)
        reopened.load()
        #expect(reopened.icon == picked, "the full sequence, modifiers and ZWJ included")
        #expect(try api.getLeafMeta(id: leafId).icon == picked, "the indexed column agrees")
        #expect(IconCatalog.toneFamily(of: reopened.icon ?? "")?.value == family.value,
                "the reloaded icon still opens its palette")
    }

    /// The undo manager groups by run-loop event: each step needs its own.
    private func nextEvent() async throws { try await Task.sleep(for: .milliseconds(50)) }

    @Test func undoGoesBackToTheYellowForm() async throws {
        let (api, leafId, url) = try makeAPI(); defer { cleanup(url) }
        let vm = LeafViewModel(leafId: leafId, api: api)
        vm.load()
        vm.saveIcon("👋")
        try await nextEvent()
        let family = try #require(IconCatalog.toneFamily(of: "👋"))
        vm.saveIcon(family.variant(.dark))
        try await nextEvent()
        vm.undo()
        #expect(vm.icon == "👋")
        #expect(try api.getLeafMeta(id: leafId).icon == "👋")
    }
}
