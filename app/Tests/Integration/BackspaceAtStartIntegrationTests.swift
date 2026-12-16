import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// Backspace at the start of a text block, through the view model and the
/// real FFI. Before the fix, the text block that followed a divider, a verse
/// or an embed was deleted and its words were lost.
@MainActor
@Suite("Backspace at the start of a block — through the view model and the FFI")
struct BackspaceAtStartIntegrationTests {

    private let words = [InlineTextFfi(content: "Ne pas perdre ", styles: []),
                         InlineTextFfi(content: "ces mots", styles: [.bold])]

    /// Every kind that cannot take text, in the core's own JSON. `.unknown`
    /// cannot be stored (the core knows all its variants); the unit tests
    /// cover it.
    private let nonTextBlocks: [(name: String, json: String)] = [
        ("Verse", #"{"Verse":{"reference":"bereshit/bereshit-1?v=1","passage":null}}"#),
        ("Embed", #"{"Embed":{"url":"https://example.com"}}"#),
        ("Image", #"{"Image":{"file":"missing.jpg","caption":[],"width":"Full"}}"#),
        ("Book", #"{"Book":{"id":"00000000-0000-0000-0000-00000000b00c"}}"#),
        ("Leaf", #"{"Leaf":{"id":"00000000-0000-0000-0000-00000000100f"}}"#),
        ("Breadcrumb", #""Breadcrumb""#),
        ("Code", #"{"Code":{"language":"swift","text":"let x = 1"}}"#),
        ("Raw", #"{"Raw":{"markdown":"> [!note] Pli"}}"#),
    ]

    private func makeVM() throws -> (LeafViewModel, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_backspace_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        let vm = LeafViewModel(leafId: try api.createLeaf(title: "Notes"), api: api)
        vm.load()
        return (vm, db)
    }

    /// Adds a block in the core's JSON, then the text block, and reloads.
    private func leaf(_ vm: LeafViewModel, previous json: String) throws -> String {
        _ = try vm.api.addBlock(leafId: vm.leafId, blockContentJson: json)
        let textJson = String(decoding: try JSONEncoder().encode(BlockContentFfi.text(words)), as: UTF8.self)
        let textId = try vm.api.addBlock(leafId: vm.leafId, blockContentJson: textJson)
        vm.load()
        return textId
    }

    /// What is on disk, as the editor would show it after a reopen.
    private func stored(_ vm: LeafViewModel) throws -> [BlockSnapshotRow] {
        LeafViewModel.flattenBlocks(try vm.api.getLeaf(id: vm.leafId).blocks, depth: 0)
            .map { BlockSnapshotRow(id: $0.id, content: $0.content, depth: $0.depth) }
    }

    /// Lets the main run loop turn, which closes the UndoManager's event
    /// group as it would between two keystrokes in the app.
    private func nextEvent() async throws { try await Task.sleep(for: .milliseconds(50)) }

    @Test func textAfterAnyNonTextBlockSurvivesBackspace() async throws {
        for kind in nonTextBlocks {
            let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
            let textId = try leaf(vm, previous: kind.json)
            let before = try stored(vm)

            let action = vm.backspaceAtStart(of: textId, spans: words)
            #expect(action == .keep, "after \(kind.name)")
            #expect(vm.blocks.first { $0.id == textId }?.spans == words, "in memory, after \(kind.name)")
            #expect(try stored(vm) == before, "on disk, after \(kind.name)")
            #expect(vm.errorMessage == nil)
        }
    }

    @Test func aDividerGoesAndTheTextStaysAndUndoBringsItBack() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let textId = try leaf(vm, previous: #""Divider""#)
        let before = try stored(vm)
        try await nextEvent()

        let action = vm.backspaceAtStart(of: textId, spans: words)
        guard case .deletePreviousDivider = action else { Issue.record("got \(action)"); return }
        let after = try stored(vm)
        #expect(after.count == 1)
        #expect(after.first?.id == textId)
        #expect(after.first?.content == .text(words))
        #expect(vm.autoFocusId == textId, "the caret stays in the text")

        try await nextEvent()
        vm.undo()
        #expect(try stored(vm) == before)
        #expect(vm.blocks.map(\.id) == before.map(\.id))
    }

    @Test func mergingIntoTextIsOneUndoStep() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let textId = try leaf(vm, previous: #"{"Text":[{"content":"Avant. ","styles":[]}]}"#)
        let previousId = try #require(vm.blocks.first?.id)
        let before = try stored(vm)
        try await nextEvent()

        #expect(vm.backspaceAtStart(of: textId, spans: words) == .mergeIntoPrevious(id: previousId))
        let after = try stored(vm)
        #expect(after.count == 1)
        #expect(after.first?.content.plainText == "Avant. Ne pas perdre ces mots")
        #expect(vm.autoFocusOffset == "Avant. ".count)

        try await nextEvent()
        vm.undo()
        #expect(try stored(vm) == before, "one undo puts back both blocks exactly")
        #expect(vm.blocks.map(\.id) == before.map(\.id))
        #expect(vm.blocks.first?.spans == [InlineTextFfi(content: "Avant. ", styles: [])])
    }

    @Test func theFirstBlockJoinsTheTitleAndUndoSplitsThemAgain() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let textJson = String(decoding: try JSONEncoder().encode(BlockContentFfi.text(words)), as: UTF8.self)
        let textId = try vm.api.addBlock(leafId: vm.leafId, blockContentJson: textJson)
        vm.load()
        let before = try stored(vm)
        try await nextEvent()

        #expect(vm.backspaceAtStart(of: textId, spans: words) == .mergeIntoTitle)
        #expect(vm.title == "NotesNe pas perdre ces mots")
        #expect(try stored(vm).isEmpty)

        try await nextEvent()
        vm.undo()
        #expect(vm.title == "Notes")
        #expect(try stored(vm) == before)
    }

    @Test func aBlockWithChildrenKeepsThem() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let textId = try leaf(vm, previous: #"{"Text":[{"content":"Avant","styles":[]}]}"#)
        vm.addBlock(type: .text, initialSpans: [InlineTextFfi(content: "enfant", styles: [])], afterId: textId)
        let childId = try #require(vm.blocks.last?.id)
        vm.flushAllBursts()
        vm.indentBlock(id: childId)
        let before = try stored(vm)
        #expect(before.last?.depth == 1, "the child is nested under the text block")

        #expect(vm.backspaceAtStart(of: textId, spans: words) == .keep)
        #expect(try stored(vm) == before)
    }
}

/// A block as the editor shows it: enough to say two leaves read the same.
struct BlockSnapshotRow: Equatable {
    let id: String
    let content: BlockContentFfi
    let depth: Int
}
