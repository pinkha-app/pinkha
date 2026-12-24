import Testing
import UIKit
import PinkhaFFI
@testable import PinkhaRichText
@testable import LeafFeature

@Suite("Formulas — drawn, typed, kept")
struct FormulaTests {
    private let font = UIFont.preferredFont(forTextStyle: .body)

    private func formula(_ tex: String, _ styles: [InlineStyleFfi] = []) -> InlineTextFfi {
        InlineTextFfi(content: tex, styles: styles + [.math])
    }

    @Test func theyGoThroughTheEditorUnchanged() {
        let spans = [InlineTextFfi(content: "So ", styles: []), formula("x^2"), formula("y", [.bold]),
                     InlineTextFfi(content: " it is", styles: [])]
        let text = spansToAttributed(spans, police: font)
        #expect(text.length == 3 + 2 + 6, "one character each")
        #expect(spans.editorLength == text.length)
        #expect(attributedToSpans(text, police: font) == spans)
        #expect(text.sourceText == "So $x^2$$y$ it is")
        #expect(spans.sourceText == text.sourceText)
    }

    @Test func jsonIsRusts() throws {
        let run = try JSONDecoder().decode(InlineTextFfi.self, from: Data(#"{"content":"x","styles":["Math"]}"#.utf8))
        #expect(run == formula("x"))
        let json = #"{"Math":{"tex":"x^2"}}"#
        let block = try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8))
        #expect(block == .math(tex: "x^2"))
        #expect(String(decoding: try JSONEncoder().encode(block), as: UTF8.self) == json)
    }

    @Test(arguments: [
        ("$x", "x"), ("so $a+b", "a+b"), ("$5 or $x", "x"), ("a $$y$", "y"), ("$\\$5", "\\$5"),
    ])
    func theLastDollarClosesOne(before: String, tex: String) {
        let text = before + "$"
        #expect(typedFormula(previous: before, current: text, caret: text.utf16.count)?.tex == tex)
    }

    @Test(arguments: ["$5 and ", "$", "5", "$ x", "$x ", "a \\$x", "$$x", "$x\n"])
    func moneyIsNotMath(before: String) {
        let text = before + "$"
        #expect(typedFormula(previous: before, current: text, caret: text.utf16.count) == nil)
    }

    @Test func aDigitAfterMeansMoney() {
        #expect(typedFormula(previous: "$5 to10", current: "$5 to$10", caret: 6) == nil)
    }

    @Test func twoDollarsAloneAreABlock() {
        let typed = typedMarkdownShortcut(from: "$", to: "$$", spans: [InlineTextFfi(content: "$$", styles: [])])
        #expect(typed?.content == .math(tex: ""))
        #expect(typedMarkdownShortcut(from: "$ 5", to: "$$ 5", spans: []) == nil)
    }

    @Test(arguments: [
        "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", "\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}",
        "\\begin{pmatrix} 1 & 0 \\\\ 0 & 1 \\end{pmatrix}", "\\int_0^1 e^{-x^2}\\,dx", "\\text{si } x \\in \\mathbb{R}",
        "\\lim_{n \\to \\infty} \\left(1 + \\frac{1}{n}\\right)^n",
    ])
    func usualFormulasAreDrawn(tex: String) throws {
        for isBlock in [true, false] {
            let drawing = try #require(Formula.drawing(of: tex, size: 20, isBlock: isBlock))
            #expect(drawing.image.size.width > 20)
            #expect(drawing.image.renderingMode == .alwaysTemplate, "it takes the colour of the text")
        }
    }

    @Test(arguments: ["\\frac{1}{", "\\ce{H2O}", "", "\\begin{nothing}x\\end{nothing}"])
    func whatCannotBeDrawnKeepsItsSource(tex: String) {
        #expect(Formula.drawing(of: tex, size: 20, isBlock: true) == nil)
        let text = spansToAttributed([formula(tex)], police: font)
        #expect(attributedToSpans(text, police: font) == (tex.isEmpty ? [] : [formula(tex)]))
    }

    @Test func thousandsOfRootsAreNotTried() {
        #expect(Formula.drawing(of: String(repeating: "\\sqrt{", count: 20_000), size: 20, isBlock: true) == nil)
    }

    @Test func aWideOneFitsTheLine() {
        let wide = FormulaAttachment(tex: Array(repeating: "x", count: 80).joined(separator: "+"), font: font)
        let bounds = wide.attachmentBounds(for: nil, proposedLineFragment: CGRect(x: 0, y: 0, width: 300, height: 20),
                                           glyphPosition: .zero, characterIndex: 0)
        #expect(bounds.width == 300)
    }

    @Test func voiceOverReadsWords() {
        #expect(spokenFormula(tex: "x^2", inFrench: true) == "x au carré")
        #expect(spokenText([InlineTextFfi(content: "So", styles: []), formula("x")]) == "So x ")
    }

    @Test func aFormulaBesideCodeStaysAFormula() {
        let spans = [formula("x"), InlineTextFfi(content: "y", styles: [.code])]
        #expect(attributedToSpans(spansToAttributed(spans, police: font), police: font) == spans)
    }

    @Test @MainActor func aCopyIsSourceForOthersAndAFormulaForPinkha() {
        let spans = [InlineTextFfi(content: "So ", styles: []), formula("x^2")]
        let view = ExpandingTextView()
        view.attributedText = spansToAttributed(spans, police: font)
        view.runsToCopy = { attributedToSpans($0, police: UIFont.preferredFont(forTextStyle: .body)) }
        var pasted: [InlineTextFfi] = []
        view.onPasteRuns = { pasted = $0; return true }
        #expect(view.accessibilityValue?.contains("$") == false, "read in words")
        view.selectedRange = NSRange(location: 0, length: 4)
        view.copy(nil)
        #expect(UIPasteboard.general.string == "So $x^2$")
        view.paste(nil)
        #expect(pasted == spans)
    }
}
