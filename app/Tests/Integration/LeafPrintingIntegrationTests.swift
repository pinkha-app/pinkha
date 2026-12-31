import Foundation
import PDFKit
import PinkhaCore
import PinkhaFFI
import Testing
import UIKit
@testable import LeafFeature

@Suite("Printing a whole leaf")
@MainActor
struct LeafPrintingIntegrationTests {
    private let api: PinkhaApi
    private let leaf: String

    init() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_print_\(UUID().uuidString).db").path
        api = try PinkhaApi(dbPath: path)
        leaf = try api.createLeaf(title: "A walk by the river")
    }

    private func write(_ markdown: String) throws {
        let first = try api.addBlock(leafId: leaf, blockContentJson: #"{"Text":[]}"#)
        _ = try api.pasteMarkdown(leafId: leaf, blockId: first, text: markdown)
    }

    private func paragraph(_ number: Int) -> String {
        "Paragraph \(number). The water was low and the stones showed; we followed the bank as far as the mill, then turned back before dark."
    }

    @Test func aLongLeafIsPrintedToItsLastWordOnLightPaper() async throws {
        let parts = (1...400).map { number in
            number % 20 == 0 ? "## Chapter \(number / 20)\n\n\(paragraph(number))" : paragraph(number)
        }
        try write(parts.joined(separator: "\n\n"))

        let clock = ContinuousClock()
        let start = clock.now
        let pdf = try await LeafPrinter.pdf(leafId: leaf, api: api)
        let took = clock.now - start
        Attachment.record(pdf, named: "long-leaf.pdf")
        Attachment.record("\(took), \(pdf.count) bytes", named: "long-leaf.txt")

        let document = try #require(PDFDocument(data: pdf))
        #expect(document.pageCount > 10)
        #expect(document.page(at: 0)?.string?.contains("A walk by the river") == true)
        let last = try #require(document.page(at: document.pageCount - 1))
        #expect(document.string?.contains("Paragraph 400.") == true)
        #expect(last.string?.isEmpty == false, "no empty page at the end")
        #expect(brightness(of: try #require(document.page(at: 0))) > 0.8)

        // The screen, halfway down.
        let place = try #require(LeafPrinter.place(
            of: paragraph(200), at: 0.5, in: pdf, screen: CGSize(width: 400, height: 870)))
        let page = try #require(document.page(at: place.page))
        #expect(page.selection(for: place.area)?.string?.contains("Paragraph 200.") == true)
        #expect(page.bounds(for: .mediaBox).contains(place.area))
    }

    @Test func everyKindOfBlockIsPrintedWithItsPicture() async throws {
        let photo = UIGraphicsImageRenderer(size: CGSize(width: 900, height: 600)).image { context in
            UIColor.systemRed.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 900, height: 600))
        }
        let vm = LeafViewModel(leafId: leaf, api: api)
        vm.load()
        await vm.addImage(PickedImage(data: try #require(photo.pngData()), fileExtension: "png"), afterId: nil)
        try write("""
        # Notes

        > A quote that stands alone.

        - [ ] Bread
        - [x] Milk

        1. One
        2. Two

        | River | Length |
        | --- | --- |
        | Seine | 777 km |

        ```swift
        let answer = 42
        ```

        Some **bold**, _italic_ and ==highlighted== words.
        """)

        let pdf = try await LeafPrinter.pdf(leafId: leaf, api: api)
        Attachment.record(pdf, named: "every-block.pdf")
        let document = try #require(PDFDocument(data: pdf))
        let words = try #require(document.string)
        for expected in ["Notes", "A quote that stands alone.", "Milk", "Seine", "let answer = 42", "bold"] {
            #expect(words.contains(expected), "\(expected) is missing")
        }
        #expect(redness(of: try #require(document.page(at: 0))) > 0.05, "the picture is not drawn")
    }

    @Test func theTopOfTheLeafIsTheTopOfTheFirstPage() async throws {
        try write(paragraph(1))
        let pdf = try await LeafPrinter.pdf(leafId: leaf, api: api)
        let place = try #require(LeafPrinter.place(of: nil, at: 0, in: pdf, screen: CGSize(width: 400, height: 870)))
        let paper = try #require(PDFDocument(data: pdf)?.page(at: 0)).bounds(for: .mediaBox)
        #expect(place.page == 0)
        #expect(place.area.maxY == paper.maxY)
    }

    // MARK: - The system's question

    private func ask(_ pages: ScreenshotPages) async -> (Data?, Int, CGRect) {
        await withCheckedContinuation { continuation in
            pages.respond { continuation.resume(returning: ($0, $1, $2)) }
        }
    }

    @Test func theEditorIsAlwaysAnswered() async throws {
        let pages = ScreenshotPages()
        #expect(await ask(pages).0 == nil, "no leaf on screen")

        let shown = NSObject(), next = NSObject()
        pages.show(shown) { throw CancellationError() }
        #expect(await ask(pages).0 == nil, "a leaf that cannot be printed")

        pages.show(next) { .init(pdf: Data([1]), page: 2, visible: CGRect(x: 0, y: 1, width: 2, height: 3)) }
        pages.hide(shown)
        let answer = await ask(pages)
        #expect(answer.0 == Data([1]))
        #expect(answer.1 == 2)
        #expect(answer.2 == CGRect(x: 0, y: 1, width: 2, height: 3))

        pages.hide(next)
        #expect(await ask(pages).0 == nil)
    }

    @Test func aSceneHasOneDelegateAndKeepsIt() throws {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let pages = ScreenshotPages.of(scene)
        #expect(ScreenshotPages.of(scene) === pages)
        #expect(scene.screenshotService?.delegate === pages)
    }

    // MARK: - What the paper looks like

    private func pixels(of page: PDFPage) -> [(red: Double, green: Double, blue: Double)] {
        let side = 60
        var bytes = [UInt8](repeating: 0, count: side * side * 4)
        guard let context = CGContext(
            data: &bytes, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
            let image = page.thumbnail(of: CGSize(width: 600, height: 800), for: .mediaBox).cgImage else { return [] }
        context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        return stride(from: 0, to: bytes.count, by: 4).map {
            (Double(bytes[$0]) / 255, Double(bytes[$0 + 1]) / 255, Double(bytes[$0 + 2]) / 255)
        }
    }

    private func brightness(of page: PDFPage) -> Double {
        let all = pixels(of: page)
        return all.reduce(0) { $0 + ($1.red + $1.green + $1.blue) / 3 } / Double(max(1, all.count))
    }

    private func redness(of page: PDFPage) -> Double {
        let all = pixels(of: page)
        return Double(all.filter { $0.red > 0.8 && $0.green < 0.5 && $0.blue < 0.5 }.count) / Double(max(1, all.count))
    }
}
