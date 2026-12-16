import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// « Apply to all leaves » from the Customize Theme sheet, through the real
/// FFI: the shown theme and settings become the app-wide default, every
/// leaf drops its own, and a reload — or a new leaf — renders with it.
@MainActor
@Suite("Apply to all leaves — the default, then reload", .serialized)
struct ApplyRenderingToAllTests {

    /// `AppSettings` writes to the standard defaults of the test host:
    /// put back what was there, so the app the tests run in is unchanged.
    private func withSettings(_ body: (AppSettings) throws -> Void) rethrows {
        let settings = AppSettings()
        let theme = settings.theme
        let defaults = settings.defaultReaderSettings
        defer {
            settings.theme = theme
            settings.defaultReaderSettings = defaults
        }
        try body(settings)
    }

    private func makeStore() throws -> (PinkhaStore, PinkhaApi, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_apply_all_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        return (PinkhaStore(api: api), api, db)
    }

    private func open(_ id: String, _ api: PinkhaApi, following defaults: LeafReaderSettings) -> LeafViewModel {
        let vm = LeafViewModel(leafId: id, api: api)
        vm.followDefaultReaderSettings(defaults)
        vm.load()
        return vm
    }

    @Test func threeCustomizedLeavesFollowTheNewDefaultAfterAReload() throws {
        try withSettings { settings in
            let (store, api, db) = try makeStore()
            defer { try? FileManager.default.removeItem(at: db) }
            settings.theme = .original
            settings.defaultReaderSettings = LeafReaderSettings()

            // Three leaves, customized three ways.
            let ids = try ["Calme", "Grasse", "Large"].map { try api.createLeaf(title: $0) }
            let calm = open(ids[0], api, following: settings.defaultReaderSettings)
            calm.saveTheme("calme")
            let bold = open(ids[1], api, following: settings.defaultReaderSettings)
            var b = bold.readerSettings; b.bold = true; b.fontFamily = "Georgia"
            bold.saveReaderSettings(b)
            let large = open(ids[2], api, following: settings.defaultReaderSettings)
            large.saveTheme("tranquille")
            var l = large.readerSettings; l.fontScale = 1.5; l.paragraphSpacing = 0
            large.saveReaderSettings(l)

            // The sheet of the third one shows Papier at 120 %, wide.
            var shown = LeafReaderSettings()
            shown.fontScale = 1.2
            shown.lineSpacing = 2.0
            shown.customLayoutEnabled = true
            let count = RenderingDefaults.applyToAllLeaves(
                theme: .papier, readerSettings: shown, settings: settings, store: store)

            #expect(count == 3)
            #expect(store.renderingResetCount == 1, "open editors are told")
            #expect(settings.theme == .papier)
            #expect(settings.defaultReaderSettings == shown)
            for id in ids {
                let reloaded = open(id, api, following: settings.defaultReaderSettings)
                #expect(reloaded.theme == nil, "\(id) kept its theme")
                #expect(!reloaded.hasOwnReaderSettings, "\(id) kept its settings")
                #expect(reloaded.readerSettings == shown)
            }
            let fresh = open(try api.createLeaf(title: "Nouvelle"), api,
                             following: settings.defaultReaderSettings)
            #expect(fresh.theme == nil && fresh.readerSettings == shown,
                    "a new leaf starts on the default")
        }
    }

    @Test func anEditorStillOpenFollowsWithoutReloading() throws {
        try withSettings { settings in
            let (store, api, db) = try makeStore()
            defer { try? FileManager.default.removeItem(at: db) }
            let id = try api.createLeaf(title: "Ouverte")
            let vm = open(id, api, following: settings.defaultReaderSettings)
            vm.saveTheme("attention")
            var own = vm.readerSettings; own.fontScale = 0.8
            vm.saveReaderSettings(own)

            var shown = LeafReaderSettings(); shown.fontScale = 1.1
            RenderingDefaults.applyToAllLeaves(
                theme: .calme, readerSettings: shown, settings: settings, store: store)
            // What `LeafView` does on `renderingResetCount`.
            vm.followDefaultRenderingAfterReset(settings.defaultReaderSettings)

            #expect(vm.theme == nil && !vm.hasOwnReaderSettings)
            #expect(vm.readerSettings.fontScale == 1.1)
            // Its next edit does not bring the old override back.
            vm.title = "Ouverte, renommée"
            vm.saveTitle()
            let reloaded = open(id, api, following: settings.defaultReaderSettings)
            #expect(reloaded.theme == nil)
            #expect(!reloaded.hasOwnReaderSettings)
        }
    }
}
