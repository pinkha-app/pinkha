import Foundation
import Testing
import UIKit
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha
@testable import PinkhaRichText

// Real typing: characters inserted one by one in the editor's own text view,
// whose delegate drives the real view model on a real database. The pure rules
// have their unit tests; this is the wiring between them.

@MainActor
final class TypingHarness {
    let vm: LeafViewModel
    let blockId: String
    private let editor: RichTextEditorCoordinator
    private let textView = ExpandingTextView()
    private let url: URL

    init(text: String = "", type: NewBlockType = .text) throws {
        url = FileManager.default.temporaryDirectory.appendingPathComponent("pinkha_typing_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: url.path)
        vm = LeafViewModel(leafId: try api.createLeaf(title: "Test"), api: api)
        vm.load()
        let spans = text.isEmpty ? [] : [InlineTextFfi(content: text, styles: [])]
        let id = try #require(vm.addBlock(type: type, initialSpans: spans))
        blockId = id
        let vm = self.vm
        editor = RichTextEditorCoordinator(parent: RichTextEditor(
            spans: .constant(spans), isFocused: .constant(true),
            onSaveSpans: { vm.saveBlock(id: id, spans: $0) },
            onNewBlock: { vm.addBlock(type: .text, initialSpans: $0, afterId: id) },
            onConvert: type == .code ? nil : { vm.convertWhileTyping(id: id, $0) },
            isCode: type == .code,
            onSettleTyping: type == .code ? nil : { vm.settleTyping(id: id, typed: $0) },
            slashCommands: NewBlockType.slashCommands,
            onSlashCommand: { pick in
                guard let type = NewBlockType(rawValue: pick.command.id) else { return }
                vm.applySlashCommand(type, to: id, pick: pick)
            }))
        editor.tv = textView
        textView.delegate = editor
        textView.text = text
        editor.textViewDidBeginEditing(textView)
        // Adding the block is a step of its own, as in an earlier turn.
        vm.startNewUndoStep()
    }

    deinit { try? FileManager.default.removeItem(at: url) }

    var text: String { textView.text }
    var menu: [String]? {
        guard let session = editor.slashSession, session.isOpen else { return nil }
        return session.matches.map(\.id)
    }

    /// One keystroke per character, as a keyboard sends them.
    func type(_ characters: String, at location: Int? = nil) {
        if let location { textView.selectedRange = NSRange(location: location, length: 0) }
        for character in characters {
            let range = textView.selectedRange
            guard editor.textView(textView, shouldChangeTextIn: range, replacementText: String(character))
            else { continue }
            textView.textStorage.replaceCharacters(in: range, with: NSAttributedString(
                string: String(character), attributes: textView.typingAttributes))
            textView.selectedRange = NSRange(location: range.location + (String(character) as NSString).length, length: 0)
            editor.textViewDidChange(textView)
        }
    }

    /// The row leaves the screen with the keyboard, still in a window.
    func endEditing() {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
        window.addSubview(textView)
        editor.textViewDidEndEditing(textView)
        textView.removeFromSuperview()
    }

    /// The double tap on a locked leaf: where the caret lands, and whether the
    /// update pass is told to leave the keyboard there.
    func takeKeyboard(at offset: Int) -> (taken: Bool, caret: Int, awaitsBinding: Bool) {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
        window.addSubview(textView)
        window.makeKeyAndVisible()
        defer { textView.removeFromSuperview(); window.isHidden = true }
        let taken = editor.takeKeyboard(at: offset)
        return (taken, textView.selectedRange.location, editor.awaitsFocusBinding)
    }

    func press(_ key: UIKeyboardHIDUsage) -> Bool { editor.slashMenuHandles(key) }
    func moveCaret(to location: Int) { textView.selectedRange = NSRange(location: location, length: 0) }

    func block() throws -> EditableBlock { try #require(vm.blocks.first { $0.id == blockId }) }

    /// The leaf as stored, not as shown.
    func stored() throws -> [BlockFfi] {
        vm.flushAllBursts()
        return try vm.api.getLeaf(id: vm.leafId).blocks
    }
}

private func plain(_ text: String) -> [InlineTextFfi] {
    text.isEmpty ? [] : [InlineTextFfi(content: text, styles: [])]
}

@MainActor
@Suite("Typing in a block — keyboard handover")
struct KeyboardHandoverTests {

    @Test func theCaretGoesWhereItIsAskedAndTheKeyboardStays() throws {
        let harness = try TypingHarness(text: "hello world")
        let handover = harness.takeKeyboard(at: 7)
        #expect(handover.taken)
        #expect(handover.caret == 7)
        #expect(handover.awaitsBinding)
    }

    @Test func aCaretPastTheTextStopsAtItsEnd() throws {
        let harness = try TypingHarness(text: "hi")
        #expect(harness.takeKeyboard(at: 9).caret == 2)
    }
}

@MainActor
@Suite("Typing in a block — markdown shortcuts")
struct MarkdownTypingTests {

    static let shortcuts: [(String, BlockContentFfi)] = [
        ("# ", .heading(level: 1, text: [])),
        ("## ", .heading(level: 2, text: [])),
        ("### ", .heading(level: 3, text: [])),
        ("#### ", .heading(level: 4, text: [])),
        ("##### ", .heading(level: 5, text: [])),
        ("###### ", .heading(level: 6, text: [])),
        ("```", .code(language: "", text: "")),
        ("> ", .quote(icon: "", text: [])),
        ("!! ", .quote(icon: "💡", text: [])),
        ("[ ] ", .todo(done: false, text: [])),
        ("[] ", .todo(done: false, text: [])),
        ("- ", .bulletedListItem([])),
        ("* ", .bulletedListItem([])),
        ("1. ", .numberedListItem([])),
        ("1) ", .numberedListItem([])),
        ("---", .divider),
    ]

    @Test(arguments: shortcuts)
    func converts(typed: String, content: BlockContentFfi) throws {
        let harness = try TypingHarness()
        harness.type(typed)
        #expect(try harness.block().content == content)
        #expect(harness.text.isEmpty, "the shortcut's characters are gone from the text view")
        #expect(try harness.stored().first?.content == content)
    }

    @Test(arguments: shortcuts)
    func undoGivesTheCharactersBackThenRemovesThem(typed: String, content: BlockContentFfi) throws {
        let harness = try TypingHarness()
        harness.type(typed)
        harness.vm.undo()
        #expect(try harness.block().content.withSpans(try harness.block().spans, done: false) == .text(plain(typed)))
        #expect(harness.vm.blocks.count == 1)
        #expect(try harness.stored().first?.content == .text(plain(typed)))
        harness.vm.undo()
        #expect(try harness.block().spans.isEmpty)
        harness.vm.redo()
        harness.vm.redo()
        #expect(try harness.block().content == content)
    }

    @Test(arguments: shortcuts.filter { $0.0 != "---" })
    func typedBeforeExistingTextKeepsIt(typed: String, content: BlockContentFfi) throws {
        let harness = try TypingHarness(text: "pain")
        harness.type(typed, at: 0)
        #expect(try harness.block().content == content.withSpans(plain("pain"), done: false))
        #expect(harness.vm.autoFocusOffset == 0, "the caret stays before the text")
    }

    @Test func threeHyphensBeforeTextStayText() throws {
        let harness = try TypingHarness(text: "pain")
        harness.type("---", at: 0)
        #expect(try harness.block().spans == plain("---pain"))
    }

    @Test func aDividerLeavesALineToWriteOn() throws {
        let harness = try TypingHarness()
        harness.type("---")
        #expect(harness.vm.blocks.map(\.content) == [.divider, .text([])])
        #expect(harness.vm.autoFocusId == harness.vm.blocks.last?.id)
    }

    @Test func theCaretFollowsTheConvertedBlock() throws {
        let harness = try TypingHarness()
        harness.vm.autoFocusId = nil
        harness.type("- ")
        #expect(harness.vm.autoFocusId == harness.blockId)
    }

    /// The next letter can beat the new row to the keyboard: it is typed in
    /// the outgoing text view and must land before the caret, not after.
    @Test func aLetterTypedDuringTheSwapIsKept() throws {
        let harness = try TypingHarness()
        harness.type("1. a")
        #expect(try harness.block().content.withSpans(try harness.block().spans, done: false)
                == .numberedListItem(plain("a")))
        #expect(harness.vm.autoFocusOffset == nil)
    }

    /// The outgoing row still shows its own text when it loses the keyboard:
    /// it must not write it over what the undo has just put back.
    @Test func theReplacedRowDoesNotOverwriteWhatUndoGaveBack() throws {
        let harness = try TypingHarness()
        harness.type("- ")
        harness.vm.undo()
        harness.endEditing()
        #expect(try harness.block().plainText == "- ")
    }

    @Test func aBulletBecomesATodo() throws {
        let harness = try TypingHarness()
        harness.type("- [ ] ")
        #expect(try harness.block().content == .todo(done: false, text: []))
    }
}

@MainActor
@Suite("Typing in a block — slash menu")
struct SlashTypingTests {

    @Test func aBlockHoldingOnlyTheQueryIsConverted() throws {
        let harness = try TypingHarness()
        harness.type("/")
        #expect(harness.menu == NewBlockType.allCases.map(\.rawValue))
        harness.type("puces")
        #expect(harness.menu == [NewBlockType.bulleted.rawValue])
        harness.type("\n")
        #expect(harness.menu == nil)
        #expect(try harness.block().content == .bulletedListItem([]))
        #expect(harness.vm.blocks.count == 1, "Return picked, it did not split the block")
    }

    @Test func aBlockWithTextKeepsIt() throws {
        let harness = try TypingHarness(text: "Pain au levain")
        harness.type(" /titre 2\n", at: 14)
        #expect(try harness.block().content == .heading(level: 2, text: plain("Pain au levain")))
        #expect(harness.vm.autoFocusOffset == nil, "nil is the end of the text")
        #expect(try harness.stored().first?.content == .heading(level: 2, text: plain("Pain au levain")))
    }

    @Test func undoGivesTheQueryBack() throws {
        let harness = try TypingHarness(text: "Pain")
        harness.type(" /h1\n", at: 4)
        harness.vm.undo()
        #expect(try harness.block().plainText == "Pain /h1")
        #expect(try harness.block().content.withSpans([], done: false) == .text([]))
        harness.vm.undo()
        #expect(try harness.block().spans == plain("Pain"))
    }

    @Test func aDividerNeverSwallowsText() throws {
        let harness = try TypingHarness(text: "Pain")
        harness.type(" /divider\n", at: 4)
        #expect(harness.vm.blocks.map(\.plainText) == ["Pain", "", ""])
        #expect(harness.vm.blocks.map { $0.content == .divider } == [false, true, false])
    }

    @Test func aSlashInAWordOrAURLStaysText() throws {
        let harness = try TypingHarness()
        harness.type("et/ou https://a")
        #expect(harness.menu == nil)
        #expect(try harness.block().spans.map(\.content).joined() == "et/ou https://a")
    }

    @Test func dismissingLeavesTheTextAlone() throws {
        let harness = try TypingHarness()
        harness.type("/tit")
        #expect(harness.press(.keyboardEscape))
        #expect(harness.menu == nil)
        harness.type("re")
        #expect(harness.menu == nil, "a dismissed menu does not come back")
        #expect(harness.text == "/titre")
        #expect(try harness.block().content.isTodo == false)
    }

    @Test func movingTheCaretAwayCloses() throws {
        let harness = try TypingHarness(text: "Pain ")
        harness.type("/", at: 5)
        #expect(harness.menu != nil)
        harness.moveCaret(to: 1)
        #expect(harness.menu == nil)
    }

    @Test func aSpaceAfterAnUnknownNameCloses() throws {
        let harness = try TypingHarness()
        harness.type("/usr")
        #expect(harness.menu == nil)
        harness.type(" bin")
        #expect(harness.menu == nil)
        #expect(harness.text == "/usr bin")
    }

    @Test func arrowsAndTabMoveTheHighlight() throws {
        let harness = try TypingHarness()
        harness.type("/titre")
        #expect(harness.press(.keyboardRightArrow))
        harness.type("\t")
        #expect(harness.press(.keyboardLeftArrow))
        harness.type("\n")
        #expect(try harness.block().content == .heading(level: 2, text: []))
        #expect(!harness.press(.keyboardRightArrow), "closed, the arrows are the editor's again")
    }
}

@MainActor
@Suite("Numbered lists in the editor")
struct NumberedListEditingTests {

    private func makeVM() throws -> LeafViewModel {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("pinkha_num_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: url.path)
        let vm = LeafViewModel(leafId: try api.createLeaf(title: "Test"), api: api)
        vm.load()
        return vm
    }

    private func numbers(_ vm: LeafViewModel) -> [String] {
        vm.blocks.map { block in
            let number = vm.numberedListOrdinal(of: block).map { "\($0)." } ?? "-"
            return String(repeating: "  ", count: block.depth) + number + block.plainText
        }
    }

    /// The rows on screen must be the tree Rust stored, or the numbers change
    /// when the leaf is opened again.
    private func expectStoredAsShown(_ vm: LeafViewModel) throws {
        let shown = numbers(vm)
        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        #expect(numbers(reopened) == shown)
    }

    private func list(_ texts: [String], in vm: LeafViewModel) throws -> [String] {
        try texts.map { try #require(vm.addBlock(type: .numbered, initialSpans: plain($0))) }
    }

    @Test func insertDeleteMoveAndUndoRenumber() throws {
        let vm = try makeVM()
        let ids = try list(["a", "b", "c"], in: vm)
        #expect(numbers(vm) == ["1.a", "2.b", "3.c"])

        vm.addBlock(type: .numbered, initialSpans: plain("new"), afterId: ids[0])
        #expect(numbers(vm) == ["1.a", "2.new", "3.b", "4.c"])

        vm.startNewUndoStep()
        vm.deleteBlock(id: ids[0])
        #expect(numbers(vm) == ["1.new", "2.b", "3.c"])
        vm.undo()
        #expect(numbers(vm) == ["1.a", "2.new", "3.b", "4.c"])

        vm.moveBlock(from: IndexSet(integer: 3), to: 0)
        #expect(numbers(vm) == ["1.c", "2.a", "3.new", "4.b"])
        try expectStoredAsShown(vm)
    }

    @Test func anotherBlockInBetweenStartsAgainAtOne() throws {
        let vm = try makeVM()
        let ids = try list(["a", "b"], in: vm)
        vm.addBlock(type: .text, initialSpans: plain("x"), afterId: ids[0])
        #expect(numbers(vm) == ["1.a", "-x", "1.b"])
    }

    @Test func indentingAndOutdentingRenumbers() throws {
        let vm = try makeVM()
        let ids = try list(["a", "b", "c"], in: vm)
        vm.indentBlock(id: ids[1])
        #expect(numbers(vm) == ["1.a", "  1.b", "2.c"])
        vm.outdentBlock(id: ids[1])
        #expect(numbers(vm) == ["1.a", "2.b", "3.c"])
    }

    @Test func returnInANestedItemStaysInItsList() throws {
        let vm = try makeVM()
        let ids = try list(["a", "b", "c"], in: vm)
        vm.indentBlock(id: ids[1])
        vm.addBlock(type: .numbered, initialSpans: plain("new"), afterId: ids[1])
        #expect(numbers(vm) == ["1.a", "  1.b", "  2.new", "2.c"])
        try expectStoredAsShown(vm)
    }

    @Test func returnOnAnItemWithNestedOnesGoesFirstAmongThem() throws {
        let vm = try makeVM()
        let ids = try list(["a", "b", "c"], in: vm)
        vm.indentBlock(id: ids[1])
        vm.addBlock(type: .numbered, initialSpans: plain("new"), afterId: ids[0])
        #expect(numbers(vm) == ["1.a", "  1.new", "  2.b", "2.c"])
        try expectStoredAsShown(vm)
    }

    /// A verse or a picture added below a nested item was shown there and
    /// saved at the root, after the whole list.
    @Test func aVerseOrAPictureBelowANestedItemStaysThere() async throws {
        let vm = try makeVM()
        let ids = try list(["a", "b", "c"], in: vm)
        vm.indentBlock(id: ids[1])
        vm.addVerse(.verse(reference: "sample/sample-1?v=1", passage: nil), afterId: ids[1])
        let pixel = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2)).pngData { $0.fill(CGRect(x: 0, y: 0, width: 2, height: 2)) }
        await vm.addImage(PickedImage(data: pixel, fileExtension: "png"), afterId: ids[1])

        #expect(vm.blocks.map(\.depth) == [0, 1, 1, 1, 0])
        #expect(vm.blocks[2].content.isImage && vm.blocks[3].content.isVerse)
        if case .image(let file, _, _) = vm.blocks[2].content, let url = ImageStorage.url(for: file) {
            try? FileManager.default.removeItem(at: url)
        }
        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        #expect(reopened.blocks == vm.blocks)
    }
}
