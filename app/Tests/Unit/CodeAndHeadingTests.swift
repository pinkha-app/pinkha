import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature
@testable import PinkhaRichText
@testable import Pinkha

@Suite("Inline code — where a typed pair of backticks is")
struct TypedInlineCodeRangeTests {

    private func range(_ previous: String, _ current: String, caret: Int) -> NSRange? {
        typedInlineCodeRange(previous: previous, current: current, caret: caret)
    }

    @Test func theClosingBacktickCompletesThePair() {
        #expect(range("a `b c", "a `b c`", caret: 7) == NSRange(location: 2, length: 5))
        #expect(range("`é📕", "`é📕`", caret: 5) == NSRange(location: 0, length: 5))
        #expect(range("`x y", "`x` y", caret: 3) == NSRange(location: 0, length: 3))
    }

    @Test func nothingElseDoes() {
        #expect(range("`", "``", caret: 2) == nil, "an empty pair")
        #expect(range("` ", "` `", caret: 3) == nil, "a blank pair")
        #expect(range("``a", "``a`", caret: 4) == nil, "a longer fence")
        #expect(range("`a\nb", "`a\nb`", caret: 5) == nil, "across lines")
        #expect(range("", "`a`", caret: 3) == nil, "a paste")
        #expect(range("a", "a`", caret: 2) == nil, "a lone backtick")
        #expect(range("`a`b", "`a`", caret: 3) == nil, "a deletion")
    }
}

@Suite("Headings — six levels that can be told apart")
struct HeadingFaceTests {

    /// From the smallest text to the largest accessibility size.
    @Test(arguments: [CGFloat(14), 17, 23, 34, 53])
    func eachLevelIsAStepLargerThanTheNext(body: CGFloat) {
        let sizes = (0...6).map { HeadingFace.size(level: $0, body: body, scale: 1) }
        #expect(sizes[6] == body)
        for (larger, smaller) in zip(sizes, sizes.dropFirst()) {
            #expect(larger / smaller >= 1.059, "at \(body)")
        }
        #expect(sizes[0] <= 80, "a word still fits a phone")
    }

    /// The title follows the reader's scale, not the system text size.
    @Test(arguments: [CGFloat(14), 17, 21])
    func theTitleKeepsItsSize(body: CGFloat) {
        #expect(abs(HeadingFace.size(level: HeadingFace.title, body: body, scale: 1) - 32) < 0.01)
        #expect(abs(HeadingFace.size(level: HeadingFace.title, body: body, scale: 1.5) - 48) < 0.01)
    }

    @Test func atTheDefaultSizeTheStepIsAtLeastTwoPoints() {
        let sizes = (1...6).map { HeadingFace.size(level: $0, body: 17, scale: 1).rounded() }
        #expect(sizes == [29, 26, 23, 21, 19, 17])
    }
}

@Suite("Code language — names and aliases")
struct CodeLanguageTests {

    @Test func aliasesShowTheLanguagesName() {
        #expect(CodeLanguage.displayName(of: "rs") == "Rust")
        #expect(CodeLanguage.displayName(of: "Swift") == "Swift")
        #expect(CodeLanguage.displayName(of: "brainfuck") == "brainfuck")
    }

    @Test func aNameNeverBreaksTheFence() {
        #expect(CodeLanguage.storable(" we`ird\nname ") == "weird name")
    }

    @Test func textOfACodeBlockIsEditedAsOneSpan() {
        let code = BlockContentFfi.code(language: "swift", text: "a\nb")
        #expect(code.spansOrEmpty == [InlineTextFfi(content: "a\nb", styles: [])])
        #expect(code.withSpans([InlineTextFfi(content: "c", styles: [.bold]), InlineTextFfi(content: "d", styles: [])])
                == .code(language: "swift", text: "cd"))
        #expect(BlockContentFfi.code(language: "", text: "").spansOrEmpty.isEmpty)
    }
}
