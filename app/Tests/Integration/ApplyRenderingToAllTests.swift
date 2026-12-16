import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// « Apply to all leaves » from the Customize Theme sheet, through the real
/// FFI: the shown theme and settings become the app-wide default, every
/// leaf drops its own, and a reload — or a new leaf — renders with it.
/// Also the sheet opened from Settings (`RenderingScope.appDefault`), whose
/// every change is that default.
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

    // ── Opened from Settings: the app-wide default ───────────────────────

    @Test func editingFromSettingsSetsTheDefaultAndANewLeafFollowsIt() throws {
        try withSettings { settings in
            let (_, api, db) = try makeStore()
            defer { try? FileManager.default.removeItem(at: db) }
            settings.theme = .original
            settings.defaultReaderSettings = LeafReaderSettings()
            // A leaf customized before: editing the default leaves it alone.
            let ownId = try api.createLeaf(title: "Sienne")
            let own = open(ownId, api, following: settings.defaultReaderSettings)
            var o = own.readerSettings; o.fontScale = 0.8
            own.saveReaderSettings(o)

            // What the sheet's controls write, from Settings.
            let editor = DefaultRenderingEditor(settings: settings)
            editor.selectTheme(.calme)
            editor.binding(\.fontScale).wrappedValue = 1.3
            editor.fontFamily.wrappedValue = "Georgia"
            editor.binding(\.paragraphSpacing).wrappedValue = 1.0

            #expect(settings.theme == .calme, "the theme is set app-wide")
            let defaults = settings.defaultReaderSettings
            #expect(defaults.fontScale == 1.3 && defaults.fontFamily == "Georgia")
            #expect(defaults.paragraphSpacing == 1.0)
            #expect(defaults.lineSpacing == AppSettings.Theme.calme.defaultLineSpacing,
                    "the theme brought its typography")

            let fresh = open(try api.createLeaf(title: "Nouvelle"), api, following: defaults)
            #expect(fresh.theme == nil, "a new leaf follows the app-wide theme")
            #expect(!fresh.hasOwnReaderSettings)
            #expect(fresh.readerSettings == defaults)

            let reopened = open(ownId, api, following: defaults)
            #expect(reopened.hasOwnReaderSettings && reopened.readerSettings.fontScale == 0.8,
                    "editing the default touched a leaf's own rendering")

            editor.fontFamily.wrappedValue = "System"
            #expect(settings.defaultReaderSettings.fontFamily == nil, "« System » is the theme's font")
        }
    }

    @Test func applyToAllFromSettingsKeepsTheDefaultAndResetsTheLeaves() throws {
        try withSettings { settings in
            let (store, api, db) = try makeStore()
            defer { try? FileManager.default.removeItem(at: db) }
            settings.theme = .original
            settings.defaultReaderSettings = LeafReaderSettings()
            let id = try api.createLeaf(title: "Tranquille")
            let leaf = open(id, api, following: settings.defaultReaderSettings)
            leaf.saveTheme("tranquille")

            let editor = DefaultRenderingEditor(settings: settings)
            editor.selectTheme(.papier)
            editor.binding(\.fontScale).wrappedValue = 1.1
            let shown = settings.defaultReaderSettings
            let count = editor.applyToAllLeaves(store: store)

            #expect(count == 1)
            #expect(settings.theme == .papier && settings.defaultReaderSettings == shown)
            let reloaded = open(id, api, following: settings.defaultReaderSettings)
            #expect(reloaded.theme == nil && reloaded.readerSettings == shown)
        }
    }

    @Test func resetFromSettingsRestoresTheThemesTypography() throws {
        try withSettings { settings in
            settings.theme = .gras
            settings.defaultReaderSettings = LeafReaderSettings().withFactoryTypography(of: .gras)
            let editor = DefaultRenderingEditor(settings: settings)
            #expect(!editor.canReset, "nothing to reset at the theme's factory settings")

            editor.binding(\.fontScale).wrappedValue = 1.5
            editor.binding(\.letterSpacing).wrappedValue = 0.1
            #expect(editor.canReset)
            editor.reset()
            #expect(!editor.canReset)
            #expect(settings.defaultReaderSettings.fontScale == 1.0)
            #expect(settings.defaultReaderSettings.bold == AppSettings.Theme.gras.defaultBold)
        }
    }

    /// In dark mode the sheet opened from Settings showed the light Calme
    /// while every leaf following the default rendered the dark one: it
    /// read the old `themeDarkVariant` toggle instead of the appearance.
    @Test func settingsPreviewsThePaletteTheLeavesRenderWith() throws {
        try withSettings { settings in
            let appearance = settings.appearance
            defer { settings.appearance = appearance }
            let editor = DefaultRenderingEditor(settings: settings)
            settings.defaultReaderSettings = LeafReaderSettings()

            settings.appearance = .system
            #expect(editor.rendersDark(deviceIsDark: true), "a dark device, followed")
            #expect(!editor.rendersDark(deviceIsDark: false))
            settings.appearance = .dark
            #expect(editor.rendersDark(deviceIsDark: false), "the app forced dark")

            var light = LeafReaderSettings(); light.themeAppearance = "light"
            settings.defaultReaderSettings = light
            #expect(!editor.rendersDark(deviceIsDark: true), "a default chosen light stays light")
        }
    }
}
