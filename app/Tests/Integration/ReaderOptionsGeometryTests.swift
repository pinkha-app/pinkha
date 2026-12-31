import Testing
import Foundation
import SwiftUI
import UIKit
import CoreText
import PinkhaFFI
import PinkhaCore
@testable import PinkhaRichText
@testable import LeafFeature

// Every reader option, measured on what UIKit actually lays out.
//
// The author reported that line spacing « and the other options » did not
// seem applied. Each test renders a fixed paragraph at two values of one
// option and checks the measured difference against the formula the code
// claims, on both surfaces:
//   • `.leaf`    — the leaf's own block list (`LeafBlockRow` in a list with
//                  `LeafBlockRowChrome`, `LeafBlockListStyle` and
//                  `ReaderRenderingEnvironment`, exactly as
//                  `LeafView.documentList` builds it);
//   • `.preview` — `ReaderThemePreview`, the Customize Theme preview.

enum RenderSurface: String, CaseIterable, CustomTestStringConvertible {
    case leaf, preview
    var testDescription: String { rawValue }
}

/// Real geometry of one rendered block's text view.
@MainActor
struct MeasuredText {
    let view: ExpandingTextView
    let frame: CGRect          // in the host's coordinates

    var font: UIFont? { view.attributedText.attribute(.font, at: 0, effectiveRange: nil) as? UIFont }

    /// The typographic bounds of each laid-out line, top to bottom, from
    /// TextKit 2 itself. (Selection rectangles extend a wrapped line to the
    /// container's edge, so they cannot tell a justified line from a ragged
    /// one.)
    var lineRects: [CGRect] {
        guard let layout = view.textLayoutManager else { return [] }
        layout.ensureLayout(for: layout.documentRange)
        var lines: [CGRect] = []
        layout.enumerateTextLayoutFragments(from: layout.documentRange.location,
                                            options: [.ensuresLayout]) { fragment in
            let origin = fragment.layoutFragmentFrame.origin
            for line in fragment.textLineFragments {
                lines.append(line.typographicBounds.offsetBy(dx: origin.x, dy: origin.y))
            }
            return true
        }
        return lines.sorted { $0.minY < $1.minY }
    }

    /// Width of the first line, as TextKit lays it out.
    var lineWidth: CGFloat { lineRects.first?.width ?? 0 }

    /// Distance between the tops of the first two lines.
    var linePitch: CGFloat {
        let lines = lineRects
        return lines.count >= 2 ? lines[1].minY - lines[0].minY : 0
    }

    /// Width available to a line.
    var containerWidth: CGFloat {
        view.bounds.width - view.textContainerInset.left - view.textContainerInset.right
            - 2 * view.textContainer.lineFragmentPadding
    }

    /// Where the glyphs start and end vertically, in host coordinates.
    var textTop: CGFloat { frame.minY + view.textContainerInset.top }
    var textBottom: CGFloat { frame.maxY - view.textContainerInset.bottom }

    var weight: CGFloat {
        guard let font else { return 0 }
        let traits = CTFontCopyTraits(font as CTFont) as NSDictionary
        return (traits[kCTFontWeightTrait] as? NSNumber).map { CGFloat($0.doubleValue) } ?? 0
    }
}

/// A surface hosted in a real window, so UIKit lays out its text views.
@MainActor
final class RenderedBlocks {
    let host: UIViewController
    private let window: UIWindow

    init(_ surface: RenderSurface, blocks: [EditableBlock], settings: LeafReaderSettings,
         theme: AppSettings.Theme = .original, width: CGFloat = 402, height: CGFloat = 1400,
         editable: Bool = true) async {
        let typography = ReaderTypographyOverrides(settings)
        let root: AnyView
        switch surface {
        case .leaf:
            root = AnyView(LeafColumnUnderTest(blocks: blocks, typography: typography,
                                               fontScale: settings.fontScale, theme: theme,
                                               editable: editable))
        case .preview:
            root = AnyView(ReaderThemePreview(
                typography: typography, fontScale: settings.fontScale, theme: theme,
                foreground: .primary,
                content: ReaderPreviewContent(blocks: blocks, editable: editable,
                                              callbacks: { _ in .inert })))
        }
        host = UIHostingController(rootView: root.environment(AppSettings()))
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: width, height: height))
        window.rootViewController = host
        window.isHidden = false
        await layout()
    }

    func close() {
        window.isHidden = true
        window.rootViewController = nil
    }

    /// Suspends between two passes, never turns the run loop itself: from a
    /// test, that holds the main queue for the whole process while frames go
    /// on being drawn, and the suites running beside this one fail (#620).
    func layout() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            host.view.layoutIfNeeded()
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    /// Every block text view, top to bottom.
    var texts: [MeasuredText] {
        Self.all(in: host.view)
            .filter { !LeafOnScreen.isHidden($0, below: host.view) }
            .map { MeasuredText(view: $0, frame: $0.convert($0.bounds, to: host.view)) }
            .sorted { $0.frame.minY < $1.frame.minY }
    }

    func text(containing needle: String) throws -> MeasuredText {
        try #require(texts.first { $0.view.text.contains(needle) }, "no text view with \(needle)")
    }

    private static func all(in view: UIView) -> [ExpandingTextView] {
        ((view as? ExpandingTextView).map { [$0] } ?? []) + view.subviews.flatMap { all(in: $0) }
    }
}

/// The leaf's block list, built from the same pieces as `LeafView.documentList`.
struct LeafColumnUnderTest: View {
    let blocks: [EditableBlock]
    let typography: ReaderTypographyOverrides
    let fontScale: Double
    let theme: AppSettings.Theme
    var editable = true

    var body: some View {
        List {
            // The leaf's iOS 27 branch: rows made reorderable, inside a
            // reorder container — which changes what row modifiers survive.
            // With the chrome inside the row, as the leaf had it, this host
            // measured +30 pt between blocks and a 16 pt margin whatever the
            // slider: `.reorderable()` had dropped the row's insets.
            if #available(iOS 27.0, *) {
                ForEach(blocks) { block in row(block) }
                    .reorderable()
                    .modifier(LeafBlockRowChrome(margin: typography.pageMargin))
            } else {
                ForEach(blocks) { block in row(block) }
                    .modifier(LeafBlockRowChrome(margin: typography.pageMargin))
            }
        }
        .modifier(LeafBlockListStyle())
        .modifier(ReorderContainerUnderTest())
        .modifier(ReaderRenderingEnvironment(theme: theme, fontScale: fontScale,
                                             typography: typography))
    }

    private func row(_ block: EditableBlock) -> some View {
        LeafBlockRow(block: .constant(block), autoFocusId: .constant(nil),
                     autoFocusOffset: .constant(nil), cb: .inert,
                     editable: editable, interactive: true) { EmptyView() }
    }
}

struct ReorderContainerUnderTest: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 27.0, *) {
            content.reorderContainer(for: EditableBlock.self) { _ in }
        } else {
            content
        }
    }
}

func textBlock(_ text: String, id: String = UUID().uuidString) -> EditableBlock {
    let spans = text.isEmpty ? [] : [InlineTextFfi(content: text, styles: [])]
    return EditableBlock(id: id, content: .text(spans), spans: spans, done: false)
}

func calloutBlock(_ text: String, icon: String = "💡") -> EditableBlock {
    let spans = text.isEmpty ? [] : [InlineTextFfi(content: text, styles: [])]
    return EditableBlock(id: UUID().uuidString, content: .quote(icon: icon, text: spans),
                         spans: spans, done: false)
}

/// Custom layout on, every other value at its default.
func customSettings(_ edit: (inout LeafReaderSettings) -> Void = { _ in }) -> LeafReaderSettings {
    var s = LeafReaderSettings()
    s.customLayoutEnabled = true
    edit(&s)
    return s
}

let longParagraph = """
    The quick brown fox jumps over the lazy dog while the patient reader \
    watches every line settle into place, one after another, until the \
    paragraph runs long enough to wrap across several lines of the page.
    """

let bodySize = UIFont.preferredFont(forTextStyle: .body).pointSize

@MainActor
@Suite("Reader options — measured in the leaf and in the preview", .serialized)
struct ReaderOptionsGeometryTests {

    private func measure(_ surface: RenderSurface, _ settings: LeafReaderSettings,
                         theme: AppSettings.Theme = .original,
                         blocks: [EditableBlock] = [textBlock(longParagraph)],
                         _ body: (RenderedBlocks) async throws -> Void) async rethrows {
        let rendered = await RenderedBlocks(surface, blocks: blocks, settings: settings, theme: theme)
        defer { rendered.close() }
        try await body(rendered)
    }

    private func value<T>(_ surface: RenderSurface, _ settings: LeafReaderSettings,
                          theme: AppSettings.Theme = .original,
                          blocks: [EditableBlock] = [textBlock(longParagraph)],
                          _ read: (RenderedBlocks) throws -> T) async throws -> T {
        var result: T?
        try await measure(surface, settings, theme: theme, blocks: blocks) { result = try read($0) }
        return try #require(result)
    }

    // ── Line spacing ──────────────────────────────────────────────────────

    /// `lineHeightMultiple` multiplies the font's natural line height.
    @Test(arguments: RenderSurface.allCases)
    func lineSpacingMultipliesTheLineHeight(surface: RenderSurface) async throws {
        let one = try await value(surface, customSettings { $0.lineSpacing = 1.0 }) { try $0.text(containing: "quick") }
        let pitchOne = one.linePitch
        let lineHeight = try #require(one.font).lineHeight
        let pitchTwo = try await value(surface, customSettings { $0.lineSpacing = 2.0 }) {
            try $0.text(containing: "quick").linePitch
        }
        #expect(abs((pitchTwo - pitchOne) - lineHeight) <= 1,
                "1.0 → 2.0 should add one line height: \(pitchOne) → \(pitchTwo), line height \(lineHeight)")
    }

    // ── Paragraph spacing ─────────────────────────────────────────────────

    @Test(arguments: RenderSurface.allCases, [0.0, 0.6, 1.5])
    func paragraphSpacingIsTheGapBetweenBlocks(surface: RenderSurface, spacing: Double) async throws {
        try await measure(surface, customSettings { $0.paragraphSpacing = spacing },
                    blocks: [textBlock("First paragraph."), textBlock("Second paragraph.")]) { r in
            let first = try r.text(containing: "First")
            let second = try r.text(containing: "Second")
            let gap = second.textTop - first.textBottom
            #expect(abs(gap - CGFloat(spacing) * bodySize) <= 1, "gap \(gap) at \(spacing)")
        }
    }

    // ── Character spacing ─────────────────────────────────────────────────

    /// `.kern` adds `letterSpacing × size` after every character, the last
    /// one included: a line of n characters widens by n × kern. Measured on
    /// TextKit's own line width (caret positions are pixel-snapped).
    @Test(arguments: RenderSurface.allCases)
    func characterSpacingWidensEveryCharacter(surface: RenderSurface) async throws {
        // One letter repeated: no kerning pair, whose removal by an explicit
        // `.kern` would blur the measure.
        let sample = "nnnnnnnnnn"
        let w0 = try await value(surface, customSettings(), blocks: [textBlock(sample)]) {
            try $0.text(containing: sample).lineWidth
        }
        let w1 = try await value(surface, customSettings { $0.letterSpacing = 0.2 }, blocks: [textBlock(sample)]) {
            try $0.text(containing: sample).lineWidth
        }
        let expected = CGFloat(sample.count) * 0.2 * bodySize
        #expect(abs((w1 - w0) - expected) <= 1, "Δwidth \(w1 - w0), expected \(expected)")
    }

    // ── Word spacing ──────────────────────────────────────────────────────

    /// Word spacing widens the spaces only: `wordSpacing × size` per space,
    /// and a line without spaces does not move.
    @Test(arguments: RenderSurface.allCases)
    func wordSpacingWidensTheSpacesOnly(surface: RenderSurface) async throws {
        func width(_ text: String, _ settings: LeafReaderSettings) async throws -> CGFloat {
            try await value(surface, settings, blocks: [textBlock(text)]) { try $0.text(containing: text).lineWidth }
        }
        let spaced = "nn nn nn nn nn"
        let spaces = CGFloat(spaced.filter { $0 == " " }.count)
        let wide = customSettings { $0.wordSpacing = 0.3 }
        let expected = spaces * 0.3 * bodySize
        let delta = try await width(spaced, wide) - width(spaced, customSettings())
        #expect(abs(delta - expected) <= 1, "Δwidth \(delta), expected \(expected) (spaces only)")
        let solid = "nnnnnnnnnn"
        let solidDelta = try await width(solid, wide) - width(solid, customSettings())
        #expect(abs(solidDelta) <= 0.5, "letters moved: Δwidth \(solidDelta) on a line without spaces")
    }

    // ── Margins ───────────────────────────────────────────────────────────

    @Test(arguments: RenderSurface.allCases)
    func marginsInsetTheText(surface: RenderSurface) async throws {
        let x0 = try await value(surface, customSettings()) { try $0.text(containing: "quick").frame.minX }
        let x1 = try await value(surface, customSettings { $0.marginScale = 0.3 }) {
            try $0.text(containing: "quick").frame.minX
        }
        #expect(abs(x0 - 20) <= 1, "default margin \(x0)")
        #expect(abs(x1 - (20 + 0.3 * 120)) <= 1, "margin at 0.3: \(x1)")
    }

    // ── Justify ───────────────────────────────────────────────────────────

    @Test(arguments: RenderSurface.allCases)
    func justifyFillsEveryLineButTheLast(surface: RenderSurface) async throws {
        for justify in [false, true] {
            try await measure(surface, customSettings { $0.justify = justify }) { r in
                let text = try r.text(containing: "quick")
                let lines = text.lineRects
                try #require(lines.count >= 3)
                let full = text.containerWidth
                if justify {
                    for line in lines.dropLast() {
                        #expect(abs(line.width - full) <= 1, "justified line \(line.width) of \(full)")
                    }
                } else {
                    #expect(lines.dropLast().contains { full - $0.width > 2 }, "ragged lines expected")
                }
                #expect(full - lines[lines.count - 1].width > 2, "the last line stays short")
            }
        }
    }

    // ── Font family, bold, size ───────────────────────────────────────────

    @Test(arguments: RenderSurface.allCases)
    func fontFamilyIsTheOnePicked(surface: RenderSurface) async throws {
        let font = try await value(surface, customSettings { $0.fontFamily = "Georgia" }) {
            try #require(try $0.text(containing: "quick").font)
        }
        #expect(font.familyName == "Georgia")
    }

    @Test(arguments: RenderSurface.allCases, [nil, "Georgia", "Charter"] as [String?])
    func boldMakesTheTextBold(surface: RenderSurface, family: String?) async throws {
        let regular = try await value(surface, customSettings { $0.fontFamily = family }) {
            try $0.text(containing: "quick").weight
        }
        let bold = try await value(surface, customSettings { $0.fontFamily = family; $0.bold = true }) {
            try $0.text(containing: "quick").weight
        }
        #expect(regular < 0.1, "regular weight \(regular) for \(family ?? "theme")")
        #expect(bold >= 0.3, "bold weight \(bold) for \(family ?? "theme")")
    }

    @Test(arguments: RenderSurface.allCases, [AppSettings.Theme.tranquille, .calme, .attention])
    func boldWorksWithEveryBundledThemeFont(surface: RenderSurface, theme: AppSettings.Theme) async throws {
        let bold = try await value(surface, customSettings { $0.bold = true }, theme: theme) {
            try $0.text(containing: "quick").weight
        }
        #expect(bold >= 0.3, "bold weight \(bold) with \(theme)")
    }

    @Test(arguments: RenderSurface.allCases)
    func textSizeScalesTheFont(surface: RenderSurface) async throws {
        let size = try await value(surface, customSettings { $0.fontScale = 1.5 }) {
            try #require(try $0.text(containing: "quick").font).pointSize
        }
        #expect(abs(size - bodySize * 1.5) <= 0.5, "size \(size)")
    }

    // ── The Customize switch ──────────────────────────────────────────────

    /// Off, the five layout values are ignored — line height natural, no
    /// kern, default paragraph gap, default margin — while justify, bold and
    /// the font still apply (`ReaderTypographyOverrides.attributedAttributes`).
    @Test(arguments: RenderSurface.allCases)
    func customizeOffIgnoresTheLayoutValues(surface: RenderSurface) async throws {
        var off = LeafReaderSettings()
        off.customLayoutEnabled = false
        off.lineSpacing = 2.4
        off.paragraphSpacing = 1.5
        off.letterSpacing = 0.2
        off.wordSpacing = 0.3
        off.marginScale = 0.6
        off.justify = true
        off.bold = true
        let sample = "nn nn nn nn nn"
        var neutral = LeafReaderSettings()
        neutral.customLayoutEnabled = false
        let w0 = try await value(surface, neutral, blocks: [textBlock(sample)]) {
            try $0.text(containing: sample).lineWidth
        }
        var neutralBold = neutral
        neutralBold.bold = true
        neutralBold.justify = true
        let naturalPitch = try await value(surface, neutralBold) { try $0.text(containing: "quick").linePitch }
        try await measure(surface, off, blocks: [textBlock(longParagraph), textBlock("Second paragraph.")]) { r in
            let text = try r.text(containing: "quick")
            #expect(abs(text.linePitch - naturalPitch) <= 0.5,
                    "line spacing applied while off: \(text.linePitch) vs \(naturalPitch)")
            #expect(abs(text.frame.minX - 20) <= 1, "margin applied while off")
            let second = try r.text(containing: "Second")
            let gap = second.textTop - text.textBottom
            #expect(abs(gap - CGFloat(ReaderTypographyOverrides.defaultParagraphSpacing) * bodySize) <= 1,
                    "paragraph gap \(gap) while off")
            #expect(text.weight >= 0.3, "bold applies with Customize off")
            let lines = text.lineRects
            #expect(abs(lines[0].width - text.containerWidth) <= 1, "justify applies with Customize off")
        }
        // Letter and word spacing ignored: the line is as wide as with no
        // spacing at all (compared at regular weight, bold being wider).
        off.bold = false
        let w1 = try await value(surface, off, blocks: [textBlock(sample)]) {
            try $0.text(containing: sample).lineWidth
        }
        #expect(abs(w1 - w0) <= 0.5, "letter or word spacing applied while off: \(w0) → \(w1)")
    }

    // ── After editing ─────────────────────────────────────────────────────

    /// Typed text keeps every option — paragraph style, letter kern, the word
    /// spacing of a typed space, and no word spacing on a letter typed after
    /// a space — in an existing paragraph and in a new, empty block.
    @Test(arguments: [false, true])
    func optionsHoldAfterTyping(newBlock: Bool) async throws {
        let settings = customSettings {
            $0.lineSpacing = 2.0
            $0.letterSpacing = 0.1
            $0.wordSpacing = 0.3
            $0.justify = true
        }
        let blocks = [newBlock ? textBlock("") : textBlock("Existing words")]
        try await measure(.leaf, settings, blocks: blocks) { r in
            let view = try #require(r.texts.first).view
            view.delegate?.textViewDidBeginEditing?(view)
            view.selectedRange = NSRange(location: (view.text as NSString).length, length: 0)
            view.insertText(newBlock ? "typed more words" : " typed more words")
            view.delegate?.textViewDidChange?(view)
            await r.layout()

            let text = try #require(view.attributedText)
            let string = text.string as NSString
            #expect(!string.contains("Write here…"), "the placeholder stayed")
            let typed = string.range(of: "typed").location
            let more = string.range(of: "more").location
            let letter = text.attributes(at: typed, effectiveRange: nil)
            let space = text.attributes(at: more - 1, effectiveRange: nil)
            let letterAfterSpace = text.attributes(at: more, effectiveRange: nil)
            let paragraph = try #require(letter[.paragraphStyle] as? NSParagraphStyle)
            #expect(paragraph.lineHeightMultiple == 2.0)
            #expect(paragraph.alignment == .justified)
            #expect(abs(((letter[.kern] as? CGFloat) ?? 0) - 0.1 * bodySize) < 0.01)
            #expect(abs(((space[.kern] as? CGFloat) ?? 0) - 0.4 * bodySize) < 0.01,
                    "a typed space is widened by the word spacing")
            #expect(abs(((letterAfterSpace[.kern] as? CGFloat) ?? 0) - 0.1 * bodySize) < 0.01,
                    "a letter typed after a space is not")
        }
    }
}
