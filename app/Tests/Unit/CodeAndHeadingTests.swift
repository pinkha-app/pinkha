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

    @Test func noLevelIsSmallerThanTheBody() {
        for body in [CGFloat(17), 23, 53] {
            let sizes = (1...6).map { HeadingFace.size(level: $0, body: body) }
            #expect(sizes == sizes.sorted(by: >))
            #expect(sizes.allSatisfy { $0 >= body }, "at \(body)")
        }
        #expect((1...3).map { HeadingFace.size(level: $0, body: 17) } == [26, 22, 18])
    }

    @Test func twoLevelsNeverLookTheSame() {
        let faces = (1...6).map {
            "\(HeadingFace.size(level: $0, body: 17)) \(HeadingFace.weight(level: $0).rawValue) \(HeadingFace.isItalic(level: $0))"
        }
        #expect(Set(faces).count == 6)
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
