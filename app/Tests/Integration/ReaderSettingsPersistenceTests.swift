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
/// tests cannot catch a text view making the whole sheet wider than the phone.
@MainActor
@Suite("Reader customization — bounded layout")
struct ReaderCustomizationLayoutTests {
    @Test(arguments: [CGFloat(320), 402, 600], [false, true])
    func longPreviewStaysInsideTheSheet(width: CGFloat, customLayout: Bool) throws {
        let prose = String(repeating: "A long paragraph must wrap inside the preview. ", count: 40)
            + "\n" + String(repeating: "unbroken", count: 80)
        let sheet = ReaderThemeCustomizationSheet(
            fontFamily: .constant("System"), bold: .constant(customLayout),
            lineSpacing: .constant(2.4), paragraphSpacing: .constant(1.0),
            letterSpacing: .constant(0.20),
            wordSpacing: .constant(0.30), marginScale: .constant(0.6),
            justify: .constant(true), customLayoutEnabled: .constant(customLayout),
            leafPreviewText: prose, canReset: true,
            previewBackground: .black, previewForeground: .white,
            onCommit: {}, onDiscard: {}, onReset: {}
        )
        let host = UIHostingController(rootView: sheet)
        let viewport = CGSize(width: width, height: 700)
        let fitting = host.sizeThatFits(in: viewport)
        #expect(fitting.width <= width + 1, "Preview text widened the sheet")

        let window = UIWindow(frame: CGRect(origin: .zero, size: viewport))
        window.rootViewController = host
        window.isHidden = false
        defer {
            window.isHidden = true
            window.rootViewController = nil
        }
        window.layoutIfNeeded()
        host.view.layoutIfNeeded()

        let preview = try #require(textView(in: host.view))
        let frame = preview.convert(preview.bounds, to: host.view)
        #expect(frame.width > 0)
        #expect(frame.minX >= 0)
        #expect(frame.maxX <= width + 1, "Preview escaped the sheet horizontally")
        #expect(frame.height > 0 && frame.height <= 200)
        // The preview does not scroll (`isScrollEnabled = false`), so its
        // `contentSize` is its own bounds and can never exceed the frame.
        // What proves the prose wraps and is clipped is the height it would
        // NEED at this width.
        let needed = preview.sizeThatFits(
            CGSize(width: frame.width, height: .greatestFiniteMagnitude)).height
        #expect(needed > frame.height,
                "Long prose should wrap and be clipped by the preview viewport")
    }

    private func textView(in view: UIView) -> UITextView? {
        if let text = view as? UITextView { return text }
        return view.subviews.lazy.compactMap { textView(in: $0) }.first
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
        #expect((attrs[.tracking] as? CGFloat) == CGFloat(0.12 * 22))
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
        #expect(reset[.tracking] == nil)
        #expect((reset[.font] as? UIFont) == editor.baseFont)
        if editing {
            #expect(textView.typingAttributes[.kern] == nil)
            #expect(textView.typingAttributes[.tracking] == nil)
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
