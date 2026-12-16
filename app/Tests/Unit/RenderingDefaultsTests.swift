import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// The rules the Customize Theme sheet relies on: the text size grid, the
/// theme a choice stores, what a theme brings, and what a leaf does in
/// memory after « Apply to all leaves ».
@MainActor
@Suite("Customize Theme — size, themes, apply to all")
struct RenderingDefaultsTests {

    // ── Text size ─────────────────────────────────────────────────────────

    @Test func theTextSizeStepsByATenth() {
        #expect(RenderingDefaults.steppedFontScale(1.0, by: 1) == 1.1)
        #expect(RenderingDefaults.steppedFontScale(1.0, by: -1) == 0.9)
    }

    @Test func theTextSizeStaysOnItsGridAfterManySteps() {
        var scale = 0.7
        for _ in 0..<9 { scale = RenderingDefaults.steppedFontScale(scale, by: 1) }
        #expect(scale == 1.6, "nine tenths from 0.7, not 1.5999999999999999")
    }

    @Test func theTextSizeStopsAtItsBounds() {
        #expect(RenderingDefaults.steppedFontScale(1.6, by: 1) == 1.6)
        #expect(RenderingDefaults.steppedFontScale(0.7, by: -1) == 0.7)
        #expect(RenderingDefaults.fontScaleRange == 0.7...1.6,
                "the same bounds as the « Themes & Settings » A− / A+")
    }

    // ── Themes ────────────────────────────────────────────────────────────

    @Test func pickingTheAppWideThemeStoresNothing() {
        #expect(RenderingDefaults.leafThemeKey(for: .calme, appTheme: .calme) == nil)
        #expect(RenderingDefaults.leafThemeKey(for: .original, appTheme: .original) == nil)
    }

    @Test func originalStaysReachableUnderAnotherAppWideTheme() {
        // Storing nil for Original sent the leaf back to the app-wide Calme.
        #expect(RenderingDefaults.leafThemeKey(for: .original, appTheme: .calme) == "original")
        #expect(AppSettings.Theme(rawValue: "original") == .original)
    }

    @Test func pickingAnotherThemeStoresItsName() {
        #expect(RenderingDefaults.leafThemeKey(for: .tranquille, appTheme: .original) == "tranquille")
    }

    @Test func eachSwatchStandsForItsTheme() {
        let options = ReaderThemeOption.all
        #expect(options.map(\.theme) == AppSettings.Theme.allCases,
                "one swatch per existing theme, none invented")
    }

    @Test func aThemeBringsItsTypographyButNotTheReadersSize() {
        var s = LeafReaderSettings()
        s.fontScale = 1.3
        s.fontFamily = "Georgia"
        s.themeAppearance = "dark"
        let gras = s.withFactoryTypography(of: .gras)
        #expect(gras.bold == AppSettings.Theme.gras.defaultBold)
        #expect(gras.lineSpacing == AppSettings.Theme.gras.defaultLineSpacing)
        #expect(gras.justify == AppSettings.Theme.gras.defaultJustify)
        #expect(gras.customLayoutEnabled == AppSettings.Theme.gras.defaultCustomLayoutEnabled)
        #expect(gras.fontScale == 1.3 && gras.fontFamily == "Georgia" && gras.themeAppearance == "dark")
    }

    // ── View model ────────────────────────────────────────────────────────

    @Test func afterApplyToAllTheOpenLeafDropsItsThemeAndSettingsInMemory() throws {
        let api = try PinkhaApi(dbPath: ":memory:")
        let id = try api.createLeaf(title: "Ouverte")
        let vm = LeafViewModel(leafId: id, api: api)
        vm.load()
        vm.saveTheme("calme")
        var own = vm.readerSettings
        own.fontScale = 1.5
        vm.saveReaderSettings(own)
        #expect(vm.hasOwnReaderSettings && vm.theme == "calme")

        var defaults = LeafReaderSettings()
        defaults.fontScale = 1.2
        defaults.paragraphSpacing = 1.0
        vm.followDefaultRenderingAfterReset(defaults)

        #expect(vm.theme == nil)
        #expect(!vm.hasOwnReaderSettings)
        #expect(vm.readerSettings == defaults)
        #expect(vm.defaultReaderSettings == defaults)
        // And it keeps following the default from then on.
        defaults.fontScale = 0.9
        vm.followDefaultReaderSettings(defaults)
        #expect(vm.readerSettings.fontScale == 0.9)
    }

    @Test func theSheetPreviewsTheSizeAndThemeItIsGiven() {
        let sheet = ReaderThemeCustomizationSheet(
            fontFamily: .constant("System"), bold: .constant(false),
            lineSpacing: .constant(1.4), paragraphSpacing: .constant(0.6),
            letterSpacing: .constant(0), wordSpacing: .constant(0),
            marginScale: .constant(0), justify: .constant(false),
            customLayoutEnabled: .constant(false),
            leafPreviewText: "", canReset: false,
            previewBackground: .black, previewForeground: .white,
            themeFontFamily: AppSettings.Theme.calme.fontFamily,
            fontScale: .constant(1.4),
            readerTheme: .calme,
            themeOptions: ReaderThemeOption.all,
            onSelectTheme: { _ in },
            onCommit: {}, onDiscard: {}, onReset: {})
        #expect(sheet.fontScale == 1.4)
        #expect(sheet.readerTheme == .calme)
        #expect(sheet.editedTypography.fontFamily == AppSettings.Theme.calme.fontFamily,
                "with « System » picked, the preview uses the theme's font")
    }
}
