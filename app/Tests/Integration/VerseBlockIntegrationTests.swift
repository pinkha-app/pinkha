import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// Verse blocks through the view model and the real FFI. No network: the
/// passage is built here, as `ontVerseBlock` would have returned it.
@MainActor
@Suite("Verse blocks — through the view model and the FFI")
struct VerseBlockIntegrationTests {

    private func makeVM() throws -> (LeafViewModel, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_verse_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        let vm = LeafViewModel(leafId: try api.createLeaf(title: "Study"), api: api)
        vm.load()
        return (vm, db)
    }

    private func passage(_ word: String, fingerprint: String) -> VersePassageFfi {
        VersePassageFfi(
            bookTitle: "Bereshit", bookFrench: "Genèse", unitNumber: 1,
            verses: [PassageVerseFfi(n: 1, runs: [
                .text("\(word) ", italic: false, strong: false, tone: .plain),
                .hebrew(transliteration: "bereshit", hebrew: "בְּרֵאשִׁית"),
                .gloss([.text("sans article", italic: false, strong: false, tone: .plain)]),
            ])],
            fingerprint: fingerprint)
    }

    private let reference = "bereshit/bereshit-1?v=1"

    @Test func anInsertedVerseSurvivesAReopen() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let content = BlockContentFfi.verse(reference: reference, passage: passage("Quand", fingerprint: "aaa"))
        vm.addVerse(content, afterId: nil)
        #expect(vm.blocks.last?.content == content)

        vm.load()
        #expect(vm.blocks.last?.content == content, "the passage is stored with the block")
    }

    @Test func aChangedPassageKeepsItsPlaceAndUndoes() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let quoted = BlockContentFfi.verse(reference: reference, passage: passage("Quand", fingerprint: "aaa"))
        vm.addVerse(quoted, afterId: nil)
        let id = try #require(vm.blocks.last?.id)
        vm.addBlock(type: .text)

        let other = BlockContentFfi.verse(
            reference: "bereshit/bereshit-2?v=1", passage: passage("Ainsi", fingerprint: "aaa"))
        vm.convertBlockContent(id: id, to: other)
        vm.load()
        #expect(vm.blocks.first { $0.content.isVerse }?.content == other)
        #expect(vm.blocks.firstIndex { $0.id == id } == vm.blocks.count - 2, "it stays where it was")

        // Changes made in one turn of the run loop undo together.
        try await Task.sleep(for: .milliseconds(50))
        vm.convertBlockContent(id: id, to: quoted)
        vm.undo()
        #expect(vm.blocks.first { $0.id == id }?.content == other)
    }

    @Test func aRefreshReplacesOnlyTheVerseBlocksInMemory() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        vm.addBlock(type: .text)
        let textId = try #require(vm.blocks.last?.id)
        vm.addVerse(.verse(reference: reference, passage: passage("Quand", fingerprint: "aaa")), afterId: nil)
        let verseId = try #require(vm.blocks.last?.id)

        let newer = BlockContentFfi.verse(reference: reference, passage: passage("Lorsque", fingerprint: "bbb"))
        vm.applyRefreshedVerses([
            try refreshed(verseId, newer),
            // A text block id never takes verse content.
            try refreshed(textId, newer),
        ])
        #expect(vm.blocks.first { $0.id == verseId }?.content == newer)
        #expect(vm.blocks.first { $0.id == textId }?.content.isVerse == false)
    }

    @Test func aLeafWithoutVersesNeverReachesTheCorpus() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        vm.addBlock(type: .text)
        let before = vm.blocks
        await vm.refreshVerses()
        #expect(vm.blocks == before)
    }

    @Test func markdownCarriesTheAttributionAndLink() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        vm.addVerse(.verse(reference: reference, passage: passage("Quand", fingerprint: "aaa")), afterId: nil)
        let markdown = try vm.api.exportLeafMarkdown(leafId: vm.leafId)
        #expect(markdown.contains("La Bible ONT"))
        #expect(markdown.contains("https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1"))
        #expect(!markdown.contains("sans article"), "glosses stay closed outside Pinkha too")
    }

    @Test func theWebLinkComesFromRust() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        #expect(try vm.api.ontVerseWebUrl(reference: reference)
                == "https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1")
        #expect(throws: PinkhaError.self) { try vm.api.ontVerseWebUrl(reference: "bereshit") }
    }

    private func refreshed(_ id: String, _ content: BlockContentFfi) throws -> RefreshedVerseBlockFfi {
        let json = #"{"block_id":"\#(id)","content":"# + String(decoding: try JSONEncoder().encode(content), as: UTF8.self) + "}"
        return try JSONDecoder().decode(RefreshedVerseBlockFfi.self, from: Data(json.utf8))
    }
}
