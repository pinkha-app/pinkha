import Foundation
import Testing
import UIKit
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha
@testable import PinkhaRichText

private func span(_ text: String, _ styles: InlineStyleFfi...) -> InlineTextFfi {
    InlineTextFfi(content: text, styles: styles)
}

@MainActor
@Suite("Inline code — typed between backticks")
struct InlineCodeTypingTests {

    @Test func theClosingBacktickMakesCodeAndTypingGoesOnOutsideIt() throws {
        let harness = try TypingHarness()
        harness.type("run `cargo test` now")
        #expect(try harness.block().spans == [span("run "), span("cargo test", .code), span(" now")])
        #expect(harness.text == "run cargo test now")
        #expect(try harness.stored().first?.content
                == .text([span("run "), span("cargo test", .code), span(" now")]))
    }

    @Test func undoGivesTheBackticksBackAndTheyStay() throws {
        let harness = try TypingHarness()
        harness.type("`x`")
        harness.vm.undo()
        #expect(try harness.block().spans == [span("`x`")])
        harness.vm.redo()
        #expect(try harness.block().spans == [span("x", .code)])
    }

    @Test func aBacktickInsideAWordOrAnEmptyPairStaysText() throws {
        for typed in ["``", "a`b", "` `", "``x`"] {
            let harness = try TypingHarness()
            harness.type(typed)
            #expect(try harness.block().spans == [span(typed)], "\(typed)")
        }
    }

    @Test func aPairBeforeExistingTextKeepsIt() throws {
        let harness = try TypingHarness(text: " après")
        harness.type("`x`", at: 0)
        #expect(try harness.block().spans == [span("x", .code), span(" après")])
    }
}

@MainActor
@Suite("Code block — typing and leaving")
struct CodeBlockTypingTests {

    @Test func everyKeyIsTextAndReturnIsALine() throws {
        let harness = try TypingHarness(type: .code)
        harness.type("# not a title\n- `a` /quote https://x.org \n@")
        #expect(try harness.block().content.plainText == "")
        #expect(try harness.stored().first?.content
                == .code(language: "", text: "# not a title\n- `a` /quote https://x.org \n@"))
        #expect(harness.vm.blocks.count == 1)
    }

    @Test func returnAfterTwoEmptyLinesLeavesTheBlock() throws {
        let harness = try TypingHarness(type: .code)
        harness.type("a\n\nb\n\n")
        #expect(harness.vm.blocks.count == 1, "one empty line separates two functions")
        harness.type("\n")
        let stored = try harness.stored()
        #expect(stored.map(\.content) == [.code(language: "", text: "a\n\nb"), .text([])])
        #expect(harness.vm.autoFocusId == harness.vm.blocks.last?.id)
    }

    @Test func returnTwiceInTheMiddleStaysInTheBlock() throws {
        let harness = try TypingHarness(text: "ab", type: .code)
        harness.type("\n\n\n\n", at: 1)
        #expect(try harness.stored().map(\.content) == [.code(language: "", text: "a\n\n\n\nb")])
    }

    @Test func changingTheLanguageKeepsTheCodeAndUndoes() throws {
        let harness = try TypingHarness(type: .code)
        harness.type("let x = 1")
        // The language is picked in a later turn than the last keystroke.
        harness.vm.flushAllBursts()
        harness.vm.startNewUndoStep()
        harness.vm.convertBlockContent(id: harness.blockId, to: .code(language: "swift", text: "let x = 1"))
        #expect(try harness.stored().first?.content == .code(language: "swift", text: "let x = 1"))
        harness.vm.undo()
        #expect(try harness.stored().first?.content == .code(language: "", text: "let x = 1"))
    }

    @Test func aBlockBecomesCodeAndBackWithItsText() throws {
        let harness = try TypingHarness(text: "let x = 1")
        harness.vm.editBlocks([harness.blockId], .changeKind(kind: .code))
        #expect(try harness.stored().first?.content == .code(language: "", text: "let x = 1"))
        #expect(try harness.block().spans == [span("let x = 1")], "the row shows the text")
        harness.vm.editBlocks([harness.blockId], .changeKind(kind: .text))
        #expect(try harness.stored().first?.content == .text([span("let x = 1")]))
    }
}

@MainActor
@Suite("Inline code — the style menu, in a real text view")
struct InlineCodeStyleTests {

    /// A text view in a window, so that UIKit handles typing attributes as it
    /// does on screen.
    private func editor(_ spans: [InlineTextFfi]) -> (RichTextEditorCoordinator, ExpandingTextView, Box) {
        let saved = Box(spans)
        let coordinator = RichTextEditorCoordinator(parent: RichTextEditor(
            spans: .constant(spans), isFocused: .constant(true), onSaveSpans: { saved.spans = $0 }))
        let textView = ExpandingTextView()
        textView.attributedText = spansToAttributed(spans, police: coordinator.parent.baseFont)
        textView.delegate = coordinator
        coordinator.tv = textView
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
        window.addSubview(textView)
        saved.window = window
        coordinator.isEditing = true
        return (coordinator, textView, saved)
    }

    private final class Box {
        var spans: [InlineTextFfi]
        var window: UIWindow?
        init(_ spans: [InlineTextFfi]) { self.spans = spans }
    }

    @Test func aSelectionTurnsIntoCodeAndBackWithItsOtherStyles() {
        let (editor, textView, saved) = editor([span("a "), span("b", .bold), span(" c")])
        textView.selectedRange = NSRange(location: 0, length: 3)
        editor.toggleCode()
        #expect(saved.spans == [span("a ", .code), span("b", .bold, .code), span(" c")])
        editor.toggleCode()
        #expect(saved.spans == [span("a "), span("b", .bold), span(" c")])
    }

    @Test func boldOnCodeKeepsItMonospaced() throws {
        let (editor, textView, saved) = editor([span("x", .code)])
        textView.selectedRange = NSRange(location: 0, length: 1)
        editor.toggleBold()
        #expect(saved.spans == [span("x", .bold, .code)])
        let font = try #require(textView.textStorage.attribute(.font, at: 0, effectiveRange: nil) as? UIFont)
        #expect(font.fontDescriptor.symbolicTraits.contains(.traitMonoSpace))
    }

    @Test func lettersTypedInsideARunKeepItsKind() {
        for (style, name) in [(InlineStyleFfi.code, "code"), (.raw, "source")] {
            let (editor, textView, saved) = editor([span("ab", style)])
            textView.selectedRange = NSRange(location: 1, length: 0)
            withExtendedLifetime(editor) { textView.insertText("x") }
            #expect(saved.spans == [span("axb", style)], "\(name)")
        }
    }
}
