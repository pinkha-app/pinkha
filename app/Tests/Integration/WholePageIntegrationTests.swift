import PDFKit
import PinkhaCore
import PinkhaFFI
import SwiftUI
import Testing
import UIKit
@testable import LeafFeature
@testable import PinkhaRichText

/// « Full Page », in the system's screenshot editor: the leaf as it is on
/// screen, and its words still words (#805).
@Suite("The whole leaf in a screenshot", .serialized)
@MainActor
struct WholePageIntegrationTests {
    private func drawn(_ leaf: String, on screen: LeafOnScreen, folded: Set<String>? = nil) async throws -> WholePage {
        // Any window will do: the leaf is drawn under it.
        screen.open(leaf)
        await screen.settle(1)
        let window = try #require(screen.window)
        let studio = PagePhotographer.Studio(
            settings: screen.settings, ambient: screen.ambient, store: screen.store, textSize: .large)
        let clock = ContinuousClock()
        var page: WholePage?
        let took = await clock.measure {
            page = await WholePage.drawn(
                of: leaf, api: screen.api, folded: folded, width: 402, in: window, studio: studio)
        }
        let whole = try #require(page)
        print("WHOLE", took, whole.pdf.count, "bytes", whole.heights)
        return whole
    }

    private func record(_ page: WholePage, as name: String) throws -> PDFDocument {
        Attachment.record(page.pdf, named: "\(name).pdf")
        return try #require(PDFDocument(data: page.pdf))
    }

    private func leaf(_ blocks: [BlockFfi], title: String, in screen: LeafOnScreen) throws -> String {
        let leaf = try screen.api.createLeaf(title: title)
        for (index, block) in blocks.enumerated() {
            let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
            try screen.api.insertBlockTree(leafId: leaf, blockJson: json, parentId: nil, index: UInt32(index))
        }
        return leaf
    }

    private func colour(of page: PDFPage) throws -> UIColor {
        let image = page.thumbnail(of: CGSize(width: 200, height: 400), for: .mediaBox)
        let pixel = try #require(image.cgImage?.cropping(to: CGRect(x: 2, y: 2, width: 1, height: 1)))
        var bytes = [UInt8](repeating: 0, count: 4)
        let context = try #require(CGContext(
            data: &bytes, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.draw(pixel, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return UIColor(red: CGFloat(bytes[0]) / 255, green: CGFloat(bytes[1]) / 255, blue: CGFloat(bytes[2]) / 255, alpha: 1)
    }

    @Test(arguments: [AppSettings.AppearanceMode.dark, .light])
    func aLongLeafKeepsItsPaperAndItsWords(_ appearance: AppSettings.AppearanceMode) async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        screen.settings.appearance = appearance
        let page = try await drawn(try screen.makeLeaf(blocks: 200), on: screen)
        let document = try record(page, as: "long-\(appearance)")

        #expect(document.pageCount == page.heights.count)
        #expect(page.heights.allSatisfy { $0 <= WholePage.tallestPage })
        let words = try #require(document.string)
        #expect(words.contains("Long leaf"))
        // Each, and once.
        for index in 0..<200 where index % 9 != 6 {
            let name = index % 9 == 3 ? "Part \(index)\n" : "Paragraph \(index)."
            #expect(words.components(separatedBy: name).count == 2, "\(name)")
        }

        var white: CGFloat = 0
        try colour(of: try #require(document.page(at: 0))).getWhite(&white, alpha: nil)
        #expect(appearance == .dark ? white < 0.3 : white > 0.8, "\(white)")
    }

    @Test func everyKindOfBlockIsThere() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        screen.settings.appearance = .dark
        let id = try leaf(
            UITestBlockKindsSeed.blocks() + UITestBlockKindsSeed.markdownBlocks() + UITestBlockKindsSeed.formulaBlocks()
                + UITestBlockKindsSeed.asideBlocks() + UITestBlockKindsSeed.diagramBlocks()
                + [BlockFfi(id: UUID().uuidString, content: .text([InlineTextFfi(content: "בראשית ברא אלהים את השמים ואת הארץ", styles: [])]))],
            title: "Every block", in: screen)
        let document = try record(try await drawn(id, on: screen), as: "every-block")
        let words = try #require(document.string)
        #expect(words.hasPrefix("Every block"))
        // A table too: its last column, and as text.
        for cell in ["Basil", "40 cm", "Notes", "Circle"] { #expect(words.contains(cell), "\(cell)") }
    }

    /// Reading needs no keyboard bar: building one for each text made a leaf
    /// slow to open and to scroll.
    @Test func theKeyboardBarIsBuiltForTheTextBeingWrittenOnly() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        screen.open(try screen.makeLeaf(blocks: 30))
        await screen.settle(1)
        func texts(in view: UIView) -> [UITextView] {
            (view as? UITextView).map { [$0] } ?? view.subviews.flatMap(texts)
        }
        let all = texts(in: try #require(screen.window))
        let bars = { all.compactMap { ($0.delegate as? RichTextEditorCoordinator)?.toolbarPill }.count }
        #expect(all.count > 5)
        #expect(bars() == 0)
        let written = try #require(all.first { $0.delegate is RichTextEditorCoordinator && $0.isEditable })
        // What the keyboard asks the text it comes up for.
        #expect(written.inputAccessoryView != nil)
        #expect(bars() == 1)
        #expect((written.delegate as? RichTextEditorCoordinator)?.btnUndo != nil)
    }

    /// The captured words stand where the screen has them only if both lay
    /// them out alike.
    @Test(arguments: [
        "One line", "", "A paragraph long enough to go to the line more than once, whatever the width it is given here.",
        "Two\nlines, and more words after the break to fill the second one", "בראשית ברא אלהים את השמים ואת הארץ",
        "Hebrew בראשית in a line of French, réfléchi et accentué 🌱",
    ])
    func wordsTakeTheRoomOfTheirTextView(_ words: String) {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 800))
        for size in [13, 17, 23, 34] as [CGFloat] {
            let font = UIFont.systemFont(ofSize: size)
            let editor = RichTextEditor(
                spans: .constant(words.isEmpty ? [] : [InlineTextFfi(content: words, styles: [])]),
                isFocused: .constant(false), placeholder: "", baseFont: font,
                onSave: nil, onNewBlock: nil, onDeleteBloc: nil, onConvert: nil)
            let insets = UIEdgeInsets(top: 4, left: 0, bottom: 4, right: 0)
            let still = editor.stillText(insets: insets, traits: .current)
            let view = ExpandingTextView()
            view.isScrollEnabled = false
            view.textContainer.lineFragmentPadding = 0
            view.textContainerInset = insets
            view.font = font
            view.attributedText = spansToAttributed(
                words.isEmpty ? [] : [InlineTextFfi(content: words, styles: [])], police: font)
            window.addSubview(view)
            for width in [120, 250, 362] as [CGFloat] {
                view.frame = CGRect(x: 0, y: 0, width: width, height: 100)
                view.layoutIfNeeded()
                let expected = view.intrinsicContentSize.height
                #expect(abs(still.height(width: width) - expected) < 1.01, "\(size) pt, \(width) wide: \(words)")
            }
        }
    }

    @Test func aLongLeafIsCutBetweenTwoRows() {
        let ends = WholePage.pageEnds(height: 2_500, cuts: [300, 950, 1_020, 1_900, 2_400], tallest: 1_000)
        #expect(ends == [950, 1_900, 2_500])
        #expect(WholePage.pageEnds(height: 2_500, cuts: [], tallest: 1_000) == [1_000, 2_000, 2_500])
        #expect(WholePage.pageEnds(height: 800, cuts: [400], tallest: 1_000) == [800])
    }

    @Test func theScreenIsFoundInThePages() {
        let page = WholePage(pdf: Data(), heights: [1_000, 500], width: 400)
        let top = page.place(at: 0, screenHeight: 300)
        #expect(top.page == 0)
        #expect(top.area == CGRect(x: 0, y: 700, width: 400, height: 300))
        let end = page.place(at: 1, screenHeight: 300)
        #expect(end.page == 1)
        #expect(end.area == CGRect(x: 0, y: 0, width: 400, height: 300))
    }
}
