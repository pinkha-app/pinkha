import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// Raw Markdown blocks and raw runs through the real core: Rust writes the
/// JSON, Swift decodes it, edits around it, and sends it back. The source
/// text must come out of the store exactly as it went in.
@MainActor
@Suite("Raw blocks — through the view model and the FFI")
struct RawBlockIntegrationTests {

    /// CRLF, tab, trailing spaces, escapes and non-Latin text: everything
    /// a careless re-encoding would normalise.
    private let markdown = "> [!warning]- Attention\r\n> ligne\t\\*brute\\*  \n| a | b |\n|---|---|\nבְּרֵאשִׁית 🌿"

    private func makeVM() throws -> (LeafViewModel, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_raw_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        let vm = LeafViewModel(leafId: try api.createLeaf(title: "Vault"), api: api)
        vm.load()
        return (vm, db)
    }

    private func json(_ value: some Encodable) throws -> String {
        String(decoding: try JSONEncoder().encode(value), as: UTF8.self)
    }

    /// The markdown of the leaf's raw block, read from what Rust stored.
    private func storedMarkdown(_ vm: LeafViewModel) throws -> String? {
        let leaf = try vm.api.getLeaf(id: vm.leafId)
        for block in leaf.blocks {
            if case .raw(let markdown) = block.content { return markdown }
        }
        return nil
    }

    @Test func aLeafWithRawBlocksOpensInTheEditor() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        // Written in the Rust serde shape, as the vault codec would.
        _ = try vm.api.addBlock(leafId: vm.leafId,
                                blockContentJson: try json(["Raw": ["markdown": markdown]]))
        _ = try vm.api.addBlock(leafId: vm.leafId, blockContentJson:
            ##"{"Text":[{"content":"voir ","styles":[]},{"content":"#projet","styles":["Raw"]}]}"##)

        vm.load()
        #expect(vm.errorMessage == nil)
        #expect(vm.blocks.count == 2)
        #expect(vm.blocks[0].content == .raw(markdown: markdown))
        #expect(vm.blocks[0].spans.isEmpty)
        #expect(vm.blocks[1].spans.last?.styles == [.raw])
    }

    @Test func swiftEncodingIsAcceptedByTheCoreByteForByte() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let id = try vm.api.addBlock(leafId: vm.leafId,
                                     blockContentJson: try json(BlockContentFfi.raw(markdown: markdown)))
        // Send it back through Swift's encoder once more, as any save would.
        try vm.api.updateBlock(leafId: vm.leafId, blockId: id,
                               contentJson: try json(BlockContentFfi.raw(markdown: markdown)))
        let stored = try #require(try storedMarkdown(vm))
        #expect(Array(stored.utf8) == Array(markdown.utf8))
    }

    @Test func editingAroundARawBlockLeavesItUntouched() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        _ = try vm.api.addBlock(leafId: vm.leafId,
                                blockContentJson: try json(["Raw": ["markdown": markdown]]))
        vm.load()
        let rawId = try #require(vm.blocks.first?.id)

        // Block-level changes and a persist of the raw block itself.
        vm.setBlockColor(id: rawId, color: "blue")
        vm.persistBlock(vm.blocks[0])
        // A save that tries to give it text: a verbatim block keeps its source.
        vm.saveBlock(id: rawId, spans: [InlineTextFfi(content: "overwritten", styles: [])])
        vm.flushAllBursts()
        // A neighbour edited as usual.
        vm.addBlock(type: .text)
        let textId = try #require(vm.blocks.last?.id)
        vm.saveBlock(id: textId, spans: [InlineTextFfi(content: "après", styles: [])])
        vm.flushAllBursts()

        vm.load()
        #expect(vm.blocks.first?.content == .raw(markdown: markdown))
        #expect(vm.blocks.first?.color == "blue")
        let stored = try #require(try storedMarkdown(vm))
        #expect(Array(stored.utf8) == Array(markdown.utf8))
    }

    @Test func aRawRunSurvivesASaveOfItsBlock() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        vm.addBlock(type: .text)
        let id = try #require(vm.blocks.last?.id)
        let spans = [InlineTextFfi(content: "Note ", styles: []),
                     InlineTextFfi(content: "[^1]", styles: [.raw])]
        vm.saveBlock(id: id, spans: spans)
        vm.flushAllBursts()

        vm.load()
        #expect(vm.blocks.last?.spans == spans)
        let leafJson = try vm.api.getLeafJson(id: vm.leafId)
        #expect(leafJson.contains(#""Raw""#), "stored as chaqaq's unit variant")
    }

    @Test func anUnknownVariantGoesBackAsTheJsonItCameIn() throws {
        // The core knows every variant it writes; Swift may lag behind. An
        // `.unknown` written back must be the same variant to Rust. Here the
        // payload is a Raw block held as opaque JSON.
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let opaque = BlockContentFfi.unknown(.object(["Raw": .object(["markdown": .string(markdown)])]))
        _ = try vm.api.addBlock(leafId: vm.leafId, blockContentJson: try json(opaque))
        let stored = try #require(try storedMarkdown(vm))
        #expect(Array(stored.utf8) == Array(markdown.utf8))
    }

    @Test func rawMarkdownIsItsPlainText() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        _ = try vm.api.addBlock(leafId: vm.leafId,
                                blockContentJson: try json(["Raw": ["markdown": "| colonne | Zéphyr |"]]))
        vm.load()
        #expect(vm.blocks.first?.content.plainText == "| colonne | Zéphyr |")
    }
}
