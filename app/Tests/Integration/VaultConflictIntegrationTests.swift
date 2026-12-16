import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore
@testable import LeafFeature

// The editor-versus-disk conflict through the real editor, the real FFI and
// the real `CoordinatedVaultFiles` (PHASE-2-VAULT-APP § 4.3, § 8.1 S4): a
// leaf changed on disk while the user types is never overwritten, and the
// user's text is never lost either.

private struct ConflictWorld {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-conflict-\(UUID().uuidString)", isDirectory: true)
    var vault: URL { base.appendingPathComponent("Vault", isDirectory: true) }

    init() throws {
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(
            at: base.appendingPathComponent("Index"), withIntermediateDirectories: true)
    }

    func openApi() throws -> PinkhaApi {
        try PinkhaApi.openVault(
            files: CoordinatedVaultFiles(root: vault),
            indexPath: base.appendingPathComponent("Index/index.db").path,
            cacheDir: base.appendingPathComponent("Cache").path)
    }

    func file(startingWith prefix: String) throws -> URL {
        let name = try #require(try FileManager.default.contentsOfDirectory(atPath: vault.path)
            .sorted().first { $0.hasPrefix(prefix) && $0.hasSuffix(".md") })
        return vault.appendingPathComponent(name)
    }

    func text(_ url: URL) throws -> String { try String(contentsOf: url, encoding: .utf8) }

    /// Obsidian on the Mac, or iCloud bringing the iPad's version.
    func writeElsewhere(_ url: URL, _ text: String) {
        var error: NSError?
        NSFileCoordinator(filePresenter: nil).coordinate(
            writingItemAt: url, options: .forReplacing, error: &error
        ) { target in try? Data(text.utf8).write(to: target, options: .atomic) }
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@MainActor
@Suite("Vault conflicts — the editor against the disk", .serialized)
struct VaultConflictIntegrationTests {

    /// An editor on a leaf with one text block, and the user typing in it.
    private func editing(_ world: ConflictWorld) throws -> (PinkhaApi, LeafViewModel, URL) {
        let api = try world.openApi()
        let id = try api.createLeaf(title: "Shared")
        let json = String(decoding: try JSONEncoder().encode(
            BlockContentFfi.text([InlineTextFfi(content: "First line.", styles: [])])), as: UTF8.self)
        _ = try api.addBlock(leafId: id, blockContentJson: json)
        let vm = LeafViewModel(leafId: id, api: api)
        vm.load()
        let block = try #require(vm.blocks.first)
        vm.saveBlock(id: block.id, spans: [InlineTextFfi(content: "First line, typed on the iPhone.", styles: [])])
        return (api, vm, try world.file(startingWith: "Shared"))
    }

    @Test func aChangeOnDiskDuringABurstIsAChoiceAndNothingIsOverwritten() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (_, vm, file) = try editing(world)
        let theirs = try world.text(file).replacingOccurrences(of: "First line.", with: "First line, edited on the Mac.")
        world.writeElsewhere(file, theirs)

        // An external change while a burst is pending does not reload (§ 3.5)…
        #expect(vm.reloadAfterExternalChange() == false)
        // …and the save of the burst meets the guard.
        vm.flushAllBursts()
        #expect(vm.conflict == .changedElsewhere)
        #expect(vm.errorMessage == nil, "a conflict is a choice, not an error: \(vm.errorMessage ?? "")")
        #expect(try world.text(file) == theirs, "the other version is untouched")
    }

    @Test func aBlockNotFoundOnAVaultIsAnErrorNotAConflict() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (_, vm, file) = try editing(world)
        vm.flushAllBursts()
        let before = try world.text(file)
        vm.report(PinkhaError.NotFound(id: UUID().uuidString.lowercased()))
        #expect(vm.conflict == nil, "Rust names a conflict itself (§ 4.5)")
        #expect(vm.errorMessage != nil)
        #expect(try world.text(file) == before)
    }

    @Test func keepBothSavesTheEditorsVersionBesideTheirs() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (api, vm, file) = try editing(world)
        let theirs = try world.text(file).replacingOccurrences(of: "First line.", with: "First line, edited on the Mac.")
        world.writeElsewhere(file, theirs)
        vm.flushAllBursts()
        #expect(vm.conflict != nil)

        let copyId = try #require(vm.keepBothAfterConflict(suffix: "my version"))
        #expect(vm.conflict == nil)
        #expect(try world.text(file) == theirs, "the original keeps the other version")
        #expect(vm.blocks.first?.plainText == "First line, edited on the Mac.", "the editor shows it")

        let copy = try api.getLeaf(id: copyId)
        #expect(copy.title.map(\.content).joined() == "Shared (my version)")
        #expect(copy.blocks.first?.content.plainText == "First line, typed on the iPhone.", "nothing typed is lost")
        #expect(copyId != vm.leafId)
    }

    @Test func useTheOtherVersionDropsOnlyTheUnsavedEdit() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (api, vm, file) = try editing(world)
        let theirs = try world.text(file).replacingOccurrences(of: "First line.", with: "First line, edited on the Mac.")
        world.writeElsewhere(file, theirs)
        vm.flushAllBursts()

        vm.useVersionOnDisk()
        #expect(vm.conflict == nil)
        #expect(vm.blocks.first?.plainText == "First line, edited on the Mac.")
        #expect(try world.text(file) == theirs)
        #expect(try api.listLeaves().count == 1, "no copy")
        // The editor saves again, from the version it now shows.
        let block = try #require(vm.blocks.first)
        vm.saveBlock(id: block.id, spans: [InlineTextFfi(content: "Agreed.", styles: [])])
        vm.flushAllBursts()
        #expect(vm.conflict == nil)
        #expect(try world.text(file).contains("Agreed."))
    }

    @Test func aTitleSavedOverAChangedFileIsTheGuardsConflict() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (_, vm, file) = try editing(world)
        vm.flushAllBursts()
        #expect(vm.conflict == nil, "nothing changed elsewhere yet")
        let theirs = try world.text(file) + "\nA line from the Mac.\n"
        world.writeElsewhere(file, theirs)
        vm.title = "Renamed on the iPhone"
        vm.saveTitle()
        #expect(vm.conflict == .changedElsewhere)
        #expect(try world.text(file) == theirs)
    }

    @Test func theEditorsLeafJsonKeepsNestingAndTitle() throws {
        let world = try ConflictWorld(); defer { world.cleanUp() }
        let (api, vm, _) = try editing(world)
        vm.flushAllBursts()
        let json = try vm.editorLeafJson()
        // What Rust reads back is the leaf the editor shows.
        let copyId = try api.keepBothLeaf(leafJson: json, suffix: "copy")
        let copy = try api.getLeaf(id: copyId)
        #expect(copy.blocks.map(\.content.plainText) == vm.blocks.map(\.plainText))
        #expect(copy.title.map(\.content).joined() == "Shared (copy)")
    }
}
