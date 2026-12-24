import Foundation
import Testing
import UIKit
import PDFKit
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature
@testable import Pinkha

@MainActor
@Suite("Places in a leaf and PDFs — found, shown, opened, undone")
struct LeafPlacesIntegrationTests {
    private func spans(_ text: String) -> [InlineTextFfi] { [InlineTextFfi(content: text, styles: [])] }

    private func bread(in harness: TypingHarness) throws -> String {
        let id = try harness.vm.api.createLeaf(title: "Bread")
        let blocks: [BlockContentFfi] = [
            .heading(level: 2, text: spans("The dough")), .text(spans("Flour.")),
            .heading(level: 2, text: spans("The oven")),
        ]
        for content in blocks {
            _ = try harness.vm.api.addBlock(
                leafId: id, blockContentJson: String(decoding: try JSONEncoder().encode(content), as: UTF8.self))
        }
        return id
    }

    @Test func aPassageIsReadFromItsLeaf() throws {
        let harness = try TypingHarness()
        let id = try bread(in: harness)
        let section = harness.vm.section(at: "pinkha://leaf/\(id)#the%20dough")
        #expect(section.title == "Bread")
        #expect(section.heading == "the dough")
        #expect(section.blocks.map(\.plainText) == ["The dough", "Flour."])
        let gone = harness.vm.section(at: "pinkha://leaf/\(id)#Gone")
        #expect(gone.title == "Bread" && gone.blocks.isEmpty)
        #expect(harness.vm.section(at: "pinkha://leaf/\(UUID().uuidString)#x").blocks.isEmpty)
    }

    @Test func aPassageOfTheLeafItselfHasNoTitle() throws {
        let harness = try TypingHarness(text: "Notes", type: .title2)
        let section = harness.vm.section(at: "#Notes")
        #expect(section.title == nil)
        #expect(section.blocks.map(\.id) == [harness.blockId])
    }

    @Test func aCopiedLinkBecomesThePassage() throws {
        let harness = try TypingHarness(text: "C# | draft", type: .title2)
        // Not the shared one, which other tests write in at the same time.
        let pasteboard = UIPasteboard.withUniqueName()
        harness.vm.copyLink(toHeading: try #require(harness.vm.blocks.first), on: pasteboard)
        let url = try #require(pasteboard.string)
        #expect(harness.vm.section(at: url).blocks.map(\.id) == [harness.blockId])

        let mention = InlineTextFfi(content: "Test > C draft", styles: [.link(url)])
        let id = try #require(harness.vm.addBlock(type: .text, initialSpans: [mention]))
        let block = try #require(harness.vm.blocks.first { $0.id == id })
        #expect(extractEmbedURL(from: block) == url)
    }

    @Test func aPDFKeepsItsNameAndItsAdditionIsUndone() async throws {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("Annual report.pdf")
        try UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 200, height: 300)).writePDF(to: source) {
            $0.beginPage(); $0.beginPage()
        }
        let harness = try TypingHarness(text: "x")
        await harness.vm.addPDF(source, afterId: harness.blockId)
        guard case .pdf(let pdf) = try harness.stored()[1].content else {
            Issue.record("a PDF was expected")
            return
        }
        defer { _ = ImageStorage.url(for: pdf.file).map { try? FileManager.default.removeItem(at: $0) } }
        #expect(pdf.title == "Annual report")
        let preview = try #require(PDFPreview(
            of: PDFFfi(file: pdf.file, page: 9), fitting: CGSize(width: 100, height: 100), scale: 1))
        #expect(preview.page == 2 && preview.pageCount == 2)
        #expect(preview.image != nil)
        #expect(PDFPreview(of: PDFFfi(file: "absent.pdf"), fitting: .zero, scale: 1) == nil)

        let reader = PDFPagesView()
        reader.document = PDFDocument(url: try #require(ImageStorage.url(for: pdf.file)))
        reader.pageToOpen = 2
        reader.layoutIfNeeded()
        reader.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        reader.layoutIfNeeded()
        #expect(reader.currentPage?.pageRef?.pageNumber == 2)

        harness.vm.undo()
        #expect(try harness.stored().count == 1)
        harness.vm.redo()
        #expect(try harness.stored()[1].content == .pdf(pdf))
    }
}
