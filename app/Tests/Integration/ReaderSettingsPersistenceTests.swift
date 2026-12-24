import Testing
import Foundation
import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore
@testable import PinkhaRichText
@testable import LeafFeature

// The customize sheet writes every one of its controls into
// `LeafReaderSettings`, which travels to Rust as a single JSON blob.
// The unit tests cover the sheet's pure logic and the UI tests cover its
// rendering, but neither would notice a field that silently fails to
// survive the round-trip — a renamed CodingKey, or a value the Rust side
// drops. That gap is what this file covers.

@MainActor
@Suite("Reader settings — persistence through the FFI")
struct ReaderSettingsPersistenceTests {

    private func makeVM() throws -> (LeafViewModel, URL) {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_reader_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: tmp.path)
        let leafId = try api.createLeaf(title: "Reader")
        return (LeafViewModel(leafId: leafId, api: api), tmp)
    }

    private func cleanup(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
        try? FileManager.default.removeItem(at: url.appendingPathExtension("wal"))
        try? FileManager.default.removeItem(at: url.appendingPathExtension("shm"))
    }

    /// A fresh leaf must open on Books' factory values, because the sheet
    /// shows them as the current state before the user touches anything.
    @Test func paragraphSpacingSurvivesAReopen() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        var s = vm.readerSettings
        s.customLayoutEnabled = true
        s.paragraphSpacing = 0.8
        s.lineSpacing = 1.2
        vm.saveReaderSettings(s)

        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        #expect(reopened.readerSettings.paragraphSpacing == 0.8)
        #expect(reopened.readerSettings.lineSpacing == 1.2, "the two spacings are independent")
    }

    @Test func freshLeafCarriesTheFactoryDefaults() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()

        let s = vm.readerSettings
        #expect(s.lineSpacing == 1.4)
        #expect(s.letterSpacing == 0.0)
        #expect(s.wordSpacing == 0.0)
        #expect(s.marginScale == 0.0)
        #expect(s.bold == false)
        #expect(s.justify == false)
        #expect(s.customLayoutEnabled == false)
        #expect(s.fontFamily == nil)
        #expect(s.themeAppearance == "settings")
    }

    /// Every control on the sheet, set to a value distinct from its
    /// default, then read back after a reload. A field dropped in the
    /// JSON bridge shows up here as a value that reverted.
    @Test func everyControlSurvivesTheRoundTrip() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()

        var s = vm.readerSettings
        s.fontFamily = "Charter"
        s.bold = true
        s.lineSpacing = 1.85
        s.letterSpacing = 0.07
        s.wordSpacing = -0.04
        s.marginScale = 0.32
        s.justify = true
        s.customLayoutEnabled = true
        s.themeAppearance = "dark"
        vm.saveReaderSettings(s)

        vm.load()
        let r = vm.readerSettings
        #expect(r.fontFamily == "Charter")
        #expect(r.bold)
        #expect(r.lineSpacing == 1.85)
        #expect(r.letterSpacing == 0.07)
        #expect(r.wordSpacing == -0.04)
        #expect(r.marginScale == 0.32)
        #expect(r.justify)
        #expect(r.customLayoutEnabled)
        #expect(r.themeAppearance == "dark")
    }

    /// "Original" in the font picker means "inherit the theme", which the
    /// model stores as `nil` rather than the string "System". Persisting
    /// the literal would make the leaf request a font family that does
    /// not exist.
    @Test func choosingOriginalClearsTheFontFamily() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()

        var s = vm.readerSettings
        s.fontFamily = "Georgia"
        vm.saveReaderSettings(s)
        vm.load()
        #expect(vm.readerSettings.fontFamily == "Georgia")

        s = vm.readerSettings
        s.fontFamily = nil
        vm.saveReaderSettings(s)
        vm.load()
        #expect(vm.readerSettings.fontFamily == nil)
    }

    /// Settings are per-leaf: Books keeps a theme on the book you set it
    /// on. Bleeding into a sibling would silently restyle other leaves.
    @Test func settingsDoNotLeakToAnotherLeaf() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_reader_\(UUID().uuidString).db")
        defer { cleanup(tmp) }
        let api = try PinkhaApi(dbPath: tmp.path)
        let a = try api.createLeaf(title: "A")
        let b = try api.createLeaf(title: "B")

        let vmA = LeafViewModel(leafId: a, api: api)
        vmA.load()
        var s = vmA.readerSettings
        s.lineSpacing = 2.1
        s.bold = true
        vmA.saveReaderSettings(s)

        let vmB = LeafViewModel(leafId: b, api: api)
        vmB.load()
        #expect(vmB.readerSettings.lineSpacing == 1.4)
        #expect(vmB.readerSettings.bold == false)
    }

    /// The sliders' extremes are reachable values, not clamped away — the
    /// sheet lets the user drag all the way to either end.
    @Test func sliderExtremesPersistUnclamped() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()

        var s = vm.readerSettings
        s.lineSpacing = 0.8          // low end of the sheet's range
        s.letterSpacing = -0.05
        s.wordSpacing = 0.30
        s.marginScale = 0.6          // high end
        vm.saveReaderSettings(s)

        vm.load()
        let r = vm.readerSettings
        #expect(r.lineSpacing == 0.8)
        #expect(r.letterSpacing == -0.05)
        #expect(r.wordSpacing == 0.30)
        #expect(r.marginScale == 0.6)
    }
}

/// Exercise SwiftUI's real negotiation with the UIKit preview. Persistence
/// tests cannot catch a text view making the whole sheet wider than the phone,
/// nor a preview that scrolls away with the controls.
@MainActor
@Suite("Reader customization — pinned, bounded preview")
struct ReaderCustomizationLayoutTests {

    private func sheet(width: CGFloat = 402, height: CGFloat = 700,
                       paragraphSpacing: Double = 0.6, customLayout: Bool = true,
                       prose: String = "") async -> Hosted {
        let sheet = ReaderThemeCustomizationSheet(
            scope: .leaf,
            previewContent: prose.isEmpty ? nil : .leaf(
                blocks: prose.components(separatedBy: "\n\n").map { textBlock($0) },
                locked: true, callbacks: { _ in .inert }),
            fontFamily: .constant("System"), bold: .constant(customLayout),
            lineSpacing: .constant(2.4), paragraphSpacing: .constant(paragraphSpacing),
            letterSpacing: .constant(0.20),
            wordSpacing: .constant(0.30), marginScale: .constant(0.6),
            justify: .constant(true), customLayoutEnabled: .constant(customLayout),
            canReset: true,
            previewBackground: .black, previewForeground: .white,
            onCommit: {}, onDiscard: {}, onReset: {}
        )
        return await Hosted(sheet, size: CGSize(width: width, height: height))
    }

    @Test(arguments: [CGFloat(320), 402, 600], [false, true])
    func longPreviewStaysInsideTheSheet(width: CGFloat, customLayout: Bool) async throws {
        // Long paragraphs, one an unbreakable word: they must still wrap,
        // and overflow the bounded preview.
        let paragraph = String(repeating: "A long paragraph must wrap inside the preview. ", count: 40)
        let prose = (Array(repeating: paragraph, count: 5) + [String(repeating: "unbroken", count: 80)])
            .joined(separator: "\n\n")
        let hosted = await sheet(width: width, customLayout: customLayout, prose: prose)
        defer { hosted.close() }
        #expect(hosted.host.sizeThatFits(in: hosted.size).width <= width + 1,
                "Preview text widened the sheet")

        let preview = try #require(hosted.previewScroll)
        let frame = preview.convert(preview.bounds, to: hosted.host.view)
        #expect(frame.minX >= 0)
        #expect(frame.maxX <= width + 1, "Preview escaped the sheet horizontally")
        // The sheet's content is the window minus its safe area, so the
        // preview is at most the height computed for the whole window.
        #expect(frame.height >= 109
                && frame.height <= ReaderThemePreview.height(inSheetOfHeight: hosted.size.height) + 1,
                "preview height \(frame.height) out of bounds")
        for text in hosted.previewTexts {
            let textFrame = text.convert(text.bounds, to: hosted.host.view)
            #expect(textFrame.width > 0)
            #expect(textFrame.minX >= 0 && textFrame.maxX <= width + 1)
        }
        // Bounded, so it scrolls in itself rather than clipping its end.
        #expect(preview.contentSize.height > preview.bounds.height,
                "Long prose should overflow the bounded preview and scroll in it")
    }

    @Test(arguments: [CGFloat(420), 700, 874])
    func thePreviewStaysPinnedWhileTheControlsScroll(height: CGFloat) async throws {
        let hosted = await sheet(height: height)
        defer { hosted.close() }
        let preview = try #require(hosted.previewScroll)
        let controls = try #require(hosted.controlsScroll)
        let before = preview.convert(preview.bounds, to: hosted.host.view)

        let bottom = max(0, controls.contentSize.height - controls.bounds.height
                         + controls.adjustedContentInset.bottom)
        #expect(bottom > 0, "the controls should need scrolling with the sliders shown")
        controls.setContentOffset(CGPoint(x: 0, y: bottom), animated: false)
        await hosted.layout()

        let after = preview.convert(preview.bounds, to: hosted.host.view)
        #expect(after == before, "the preview moved with the controls")
        #expect(after.minY >= 0 && after.maxY <= height)
        // Medium detent: the controls keep most of the sheet.
        #expect(controls.bounds.height >= height * 0.45)
    }

    @Test func thePreviewShowsTwoParagraphsSpacedByTheParagraphSlider() async throws {
        func gap(_ spacing: Double) async throws -> CGFloat {
            // Wide and tall enough for two paragraphs to fit the preview's
            // 240 pt at these settings (72 pt margins, line spacing 2.4): it
            // is a List, whose off-screen rows are not laid out yet.
            let hosted = await sheet(width: 700, height: 1000, paragraphSpacing: spacing)
            defer { hosted.close() }
            let texts = hosted.previewTexts
            try #require(texts.count >= 2)
            let first = texts[0].convert(texts[0].bounds, to: hosted.host.view)
            let second = texts[1].convert(texts[1].bounds, to: hosted.host.view)
            // Glyphs end above the first view's bottom inset, start below
            // the second view's top inset.
            return (second.minY + texts[1].textContainerInset.top)
                - (first.maxY - texts[0].textContainerInset.bottom)
        }
        let body = UIFont.preferredFont(forTextStyle: .body).pointSize
        for spacing in [0.0, 0.6, 1.5] {
            let expected = ReaderTypographyOverrides(paragraphSpacing: spacing,
                                                     customLayoutEnabled: true)
                .paragraphGap(baseFontSize: body)
            #expect(abs(try await gap(spacing) - expected) < 0.5, "gap at \(spacing)")
        }
        #expect(try await gap(1.5) > gap(0.0) + 20, "the slider must visibly move the paragraphs")
    }

    /// A sheet hosted in a real window, so UIKit lays out its text views.
    @MainActor
    final class Hosted {
        let host: UIHostingController<ReaderThemeCustomizationSheet>
        let size: CGSize
        private let window: UIWindow

        init(_ sheet: ReaderThemeCustomizationSheet, size: CGSize) async {
            self.size = size
            host = UIHostingController(rootView: sheet)
            window = UIWindow(frame: CGRect(origin: .zero, size: size))
            window.rootViewController = host
            window.isHidden = false
            await layout()
        }

        func close() {
            window.isHidden = true
            window.rootViewController = nil
        }

        func layout() async {
            // The preview is a List: its cells arrive on a run-loop turn.
            // Suspended, never spun (cf. `RenderedBlocks.layout`).
            for _ in 0..<4 {
                window.layoutIfNeeded()
                host.view.layoutIfNeeded()
                try? await Task.sleep(for: .milliseconds(20))
            }
        }

        var previewTexts: [ExpandingTextView] {
            guard let preview = previewScroll else { return [] }
            return Self.all(ExpandingTextView.self, in: preview)
                .filter { !LeafOnScreen.isHidden($0, below: preview) }
                .sorted { $0.convert($0.bounds, to: nil).minY < $1.convert($1.bounds, to: nil).minY }
        }

        /// The scroll view holding the preview's paragraphs.
        var previewScroll: UIScrollView? {
            Self.all(UIScrollView.self, in: host.view).first {
                !($0 is UITextView) && !Self.all(ExpandingTextView.self, in: $0).isEmpty
            }
        }

        /// The other one: the settings.
        var controlsScroll: UIScrollView? {
            let preview = previewScroll
            return Self.all(UIScrollView.self, in: host.view).first {
                !($0 is UITextView) && $0 !== preview
                    && Self.all(ExpandingTextView.self, in: $0).isEmpty
                    && $0.contentSize.height > 0
            }
        }

        private static func all<T: UIView>(_: T.Type, in view: UIView) -> [T] {
            ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { all(T.self, in: $0) }
        }
    }
}

@MainActor
@Suite("Reader typography — refresh existing blocks")
struct ReaderTypographyRenderingTests {
    @Test(arguments: [false, true])
    func settingsRefreshWithoutChangingTheText(editing: Bool) throws {
        let spans = [InlineTextFfi(content: "A paragraph that stays unchanged.", styles: [])]
        var editor = RichTextEditor(spans: .constant(spans), isFocused: .constant(false))
        let coordinator = editor.makeCoordinator()
        let textView = ExpandingTextView()
        coordinator.isEditing = editing
        editor.synchronizeText(textView, coordinator: coordinator, isEnabled: editing)
        let originalText = textView.text
        let selection = NSRange(location: 4, length: 5)
        textView.selectedRange = selection

        let typography = ReaderTypographyOverrides(
            bold: true, lineSpacingMultiple: 1.96, letterSpacing: 0.08,
            wordSpacing: 0.12, justify: true, customLayoutEnabled: true,
            fontFamily: "Georgia")
        editor.baseFont = typography.resolvedFont(theme: .original, size: 22)
        editor.extraAttrs = typography.attributedAttributes(baseFontSize: 22)
        editor.synchronizeText(textView, coordinator: coordinator, isEnabled: editing)

        let attrs = textView.attributedText.attributes(at: 0, effectiveRange: nil)
        let paragraph = try #require(attrs[.paragraphStyle] as? NSParagraphStyle)
        let font = try #require(attrs[.font] as? UIFont)
        #expect(textView.text == originalText)
        #expect(font == editor.baseFont)
        #expect(font.familyName == "Georgia")
        #expect(paragraph.lineHeightMultiple == 1.96)
        #expect(paragraph.alignment == .justified)
        #expect((attrs[.kern] as? CGFloat) == CGFloat(0.08 * 22))
        // Word spacing widens the spaces only ("A paragraph…": index 1).
        let space = textView.attributedText.attributes(at: 1, effectiveRange: nil)
        #expect(abs(((space[.kern] as? CGFloat) ?? 0) - CGFloat(0.08 * 22 + 0.12 * 22)) < 0.001)
        #expect(attrs[.tracking] == nil)
        if editing {
            #expect(textView.selectedRange == selection)
            let typing = try #require(textView.typingAttributes[.paragraphStyle] as? NSParagraphStyle)
            #expect(typing.lineHeightMultiple == 1.96)
        }

        // Reset must remove the old paragraph and spacing attributes too.
        editor.baseFont = .systemFont(ofSize: 17)
        editor.extraAttrs = nil
        editor.synchronizeText(textView, coordinator: coordinator, isEnabled: editing)
        let reset = textView.attributedText.attributes(at: 0, effectiveRange: nil)
        let resetParagraph = reset[.paragraphStyle] as? NSParagraphStyle
        #expect((resetParagraph?.lineHeightMultiple ?? 0) == 0)
        #expect(reset[.kern] == nil)
        #expect(textView.attributedText.attributes(at: 1, effectiveRange: nil)[.kern] == nil)
        #expect((reset[.font] as? UIFont) == editor.baseFont)
        if editing {
            #expect(textView.typingAttributes[.kern] == nil)
            #expect(textView.typingAttributes[.pinkhaWordSpacing] == nil)
        }
    }

    @Test func readerBoldPreservesTheSelectedFamilyAndInlineStyles() throws {
        let base = try #require(UIFont(name: "Georgia-Bold", size: 20))
        let spans = [InlineTextFfi(content: "Plain", styles: []),
                     InlineTextFfi(content: "Italic", styles: [.italic, .underline])]
        let rendered = spansToAttributed(spans, police: base)
        let plainFont = try #require(rendered.attribute(.font, at: 0, effectiveRange: nil) as? UIFont)
        let italicFont = try #require(rendered.attribute(.font, at: 5, effectiveRange: nil) as? UIFont)
        #expect(plainFont == base)
        #expect(italicFont.familyName == base.familyName)
        #expect(italicFont.fontDescriptor.symbolicTraits.contains(.traitBold))
        #expect(italicFont.fontDescriptor.symbolicTraits.contains(.traitItalic))
        #expect(attributedToSpans(rendered, police: base) == spans)
    }
}
