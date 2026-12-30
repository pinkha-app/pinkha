import Foundation
import PDFKit
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import LeafFeature
import PinkhaCore
import PinkhaFFI
@testable import PinkhaRichText

@Suite("Copying blocks and pasting them — view model, pasteboard and the real FFI")
@MainActor
struct BlockCopyIntegrationTests {
    private let api: PinkhaApi
    private let pasteboard = UIPasteboard.withUniqueName()

    init() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_copy_\(UUID().uuidString).db").path
        api = try PinkhaApi(dbPath: path)
    }

    private func leaf(_ blocks: [BlockFfi]) throws -> LeafViewModel {
        let id = try api.createLeaf(title: "Leaf")
        for (index, block) in blocks.enumerated() {
            let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
            try api.insertBlockTree(leafId: id, blockJson: json, parentId: nil, index: UInt32(index))
        }
        let vm = LeafViewModel(leafId: id, api: api)
        vm.load()
        return vm
    }

    private func block(_ content: BlockContentFfi, _ children: [BlockFfi] = []) -> BlockFfi {
        BlockFfi(id: UUID().uuidString, content: content, children: children)
    }

    private func text(_ content: String, _ styles: [InlineStyleFfi] = []) -> [InlineTextFfi] {
        [InlineTextFfi(content: content, styles: styles)]
    }

    private var png: Data {
        UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).pngData { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
        }
    }

    private var pdf: Data {
        UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 200, height: 200)).pdfData { context in
            context.beginPage()
            ("Report" as NSString).draw(at: .zero, withAttributes: nil)
        }
    }

    private func wait(until done: () -> Bool) async throws {
        for _ in 0..<200 where !done() { try await Task.sleep(for: .milliseconds(50)) }
    }

    @Test func aBlockIsPastedWithItsStylesAndChildrenIntoAnotherLeaf() throws {
        let source = try leaf([
            block(.bulletedListItem(text("Fruit", [.bold])), [block(.todo(done: true, text: text("Apple")))]),
            block(.text(text("Not copied"))),
        ])
        #expect(source.copyBlock(id: source.blocks[0].id, to: pasteboard))
        let markdown = try #require(pasteboard.string)
        #expect(markdown.contains("- **Fruit**"))
        #expect(markdown.contains("- [x] Apple"))

        let target = try leaf([block(.text(text("Above"))), block(.text([]))])
        #expect(target.pasteFromBoard(pasteboard, at: target.blocks[1].id))
        #expect(target.blocks.map(\.plainText) == ["Above", "Fruit", "Apple"])
        #expect(target.blocks[1].spans == text("Fruit", [.bold]))
        #expect(target.blocks[2].depth == 1)
        #expect(target.blocks[2].done)
        #expect(Set(target.blocks.map(\.id)).isDisjoint(with: source.blocks.map(\.id)))

        target.undo()
        #expect(target.blocks.map(\.plainText) == ["Above", ""])
        target.redo()
        #expect(target.blocks.map(\.plainText) == ["Above", "Fruit", "Apple"])
    }

    @Test func aPictureAloneIsAlsoAPictureForTheOtherApps() async throws {
        let source = try leaf([block(.text(text("Before")))])
        await source.addImage(PickedImage(data: png, fileExtension: "png"), afterId: nil)
        let picture = try #require(source.blocks.last)
        guard case .image(let file, _, _) = picture.content else { Issue.record("no picture"); return }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }

        source.copyBlock(id: picture.id, to: pasteboard)
        #expect(pasteboard.hasImages)
        #expect(!pasteboard.hasStrings)
        #expect(source.pasteFromBoard(pasteboard, at: source.blocks[0].id))
        #expect(source.blocks.count == 3)
        #expect(source.blocks[1].content == picture.content)
    }

    @Test func aPDFOnThePasteboardBecomesABlockUnderTheOneWrittenIn() async throws {
        let vm = try leaf([block(.text(text("Above"))), block(.text(text("Below")))])
        pasteboard.setData(pdf, forPasteboardType: UTType.pdf.identifier)
        #expect(vm.pasteFromBoard(pasteboard, at: vm.blocks[0].id))
        try await wait { vm.blocks.count == 3 }
        try #require(vm.blocks.count == 3, "\(vm.errorMessage ?? "no error said")")
        guard case .pdf(let pasted) = vm.blocks[1].content else { Issue.record("no PDF"); return }
        let url = try #require(ImageStorage.url(for: pasted.file))
        defer { try? FileManager.default.removeItem(at: url) }
        #expect(PDFDocument(url: url)?.pageCount == 1)
    }

    @Test func aPictureOfAnotherAppBecomesABlock() async throws {
        let vm = try leaf([block(.text(text("Above")))])
        pasteboard.setData(png, forPasteboardType: UTType.png.identifier)
        #expect(vm.pasteFromBoard(pasteboard, at: vm.blocks[0].id))
        try await wait { vm.blocks.count == 2 }
        try #require(vm.blocks.count == 2, "\(vm.errorMessage ?? "no error said")")
        guard case .image(let file, _, _) = vm.blocks[1].content else { Issue.record("no picture"); return }
        if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) }
    }

    @Test func aPastedFileKeepsItsNameOnce() throws {
        for name in ["Report", "Report.pdf", "Report.PDF", "../Report"] {
            let file = try BorrowedFile(writing: pdf, name: name, type: .pdf)
            defer { file.discard() }
            #expect(file.url.lastPathComponent == "Report.pdf")
        }
        let unnamed = try BorrowedFile(writing: png, name: nil, type: .png)
        defer { unnamed.discard() }
        #expect(unnamed.url.lastPathComponent == "Pasted.png")
    }

    @Test func plainTextIsLeftToTheTextView() throws {
        let vm = try leaf([block(.text(text("Above")))])
        pasteboard.string = "Some words"
        #expect(!vm.pasteFromBoard(pasteboard, at: vm.blocks[0].id))
        #expect(!BlocksPasteboard.holdsBlocksOrFile(pasteboard))
        #expect(vm.blocks.count == 1)
    }

    @Test func aNewBlockAtTheEndGoesUnderAPictureWhateverWasWrittenIn() async throws {
        let vm = try leaf([block(.text(text("Written in"))), block(.divider)])
        await vm.addImage(PickedImage(data: png, fileExtension: "png"), afterId: nil)
        guard case .image(let file, _, _) = vm.blocks.last?.content else { Issue.record("no picture"); return }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        vm.activeBlockId = vm.blocks[0].id
        vm.addBlock(type: .quote, afterId: nil)
        #expect(vm.blocks.count == 4)
        guard case .quote = vm.blocks.last?.content else { Issue.record("not at the end"); return }
    }
}
