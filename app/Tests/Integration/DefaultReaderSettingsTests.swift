import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// Settings → Rendering: a leaf without its own settings renders with the
/// app-wide default and follows it; editing from the leaf detaches it;
/// "Use default rendering" and "Apply to all leaves" attach it back.
@MainActor
@Suite("Reader settings — the app-wide default and a leaf's own")
struct DefaultReaderSettingsTests {

    private var wide: LeafReaderSettings {
        var s = LeafReaderSettings()
        s.lineSpacing = 2.0
        s.customLayoutEnabled = true
        return s
    }

    private func makeLibrary() throws -> (PinkhaApi, String, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_default_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        return (api, try api.createLeaf(title: "Leaf"), db)
    }

    private func open(_ id: String, _ api: PinkhaApi, default defaults: LeafReaderSettings) -> LeafViewModel {
        let vm = LeafViewModel(leafId: id, api: api)
        vm.followDefaultReaderSettings(defaults)
        vm.load()
        return vm
    }

    @Test func aLeafWithoutItsOwnRendersWithTheDefault() throws {
        let (api, id, db) = try makeLibrary(); defer { try? FileManager.default.removeItem(at: db) }
        let vm = open(id, api, default: wide)
        #expect(!vm.hasOwnReaderSettings)
        #expect(vm.readerSettings.lineSpacing == 2.0)
    }

    @Test func changingTheDefaultReRendersALeafThatFollowsIt() throws {
        let (api, id, db) = try makeLibrary(); defer { try? FileManager.default.removeItem(at: db) }
        let vm = open(id, api, default: LeafReaderSettings())
        vm.followDefaultReaderSettings(wide)
        #expect(vm.readerSettings.lineSpacing == 2.0)
    }

    @Test func editingFromTheLeafDetachesItFromTheDefault() throws {
        let (api, id, db) = try makeLibrary(); defer { try? FileManager.default.removeItem(at: db) }
        let vm = open(id, api, default: wide)
        var s = vm.readerSettings
        s.fontScale = 1.3
        vm.saveReaderSettings(s)
        #expect(vm.hasOwnReaderSettings)

        // Reopened under another default, the leaf keeps its own.
        let reopened = open(id, api, default: LeafReaderSettings())
        #expect(reopened.hasOwnReaderSettings)
        #expect(reopened.readerSettings.fontScale == 1.3)
        #expect(reopened.readerSettings.lineSpacing == 2.0, "it started from the default it was showing")
        reopened.followDefaultReaderSettings(LeafReaderSettings())
        #expect(reopened.readerSettings.fontScale == 1.3, "a new default does not touch a leaf with its own")
    }

    @Test func useDefaultRenderingAttachesTheLeafBack() throws {
        let (api, id, db) = try makeLibrary(); defer { try? FileManager.default.removeItem(at: db) }
        let vm = open(id, api, default: wide)
        var s = vm.readerSettings
        s.fontScale = 1.3
        vm.saveReaderSettings(s)

        vm.useDefaultReaderSettings()
        #expect(!vm.hasOwnReaderSettings)
        #expect(vm.readerSettings == wide)
        #expect(!open(id, api, default: wide).hasOwnReaderSettings, "persisted, not only in memory")
    }

    @Test func applyToAllLeavesAttachesEveryLeafBack() throws {
        let (api, id, db) = try makeLibrary(); defer { try? FileManager.default.removeItem(at: db) }
        let vm = open(id, api, default: wide)
        var s = vm.readerSettings
        s.fontScale = 1.3
        vm.saveReaderSettings(s)

        #expect(try api.resetAllReaderSettings() == 1)
        #expect(!open(id, api, default: wide).hasOwnReaderSettings)
    }
}
