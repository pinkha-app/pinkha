import Testing
import PinkhaFFI
import PinkhaRichText
@testable import Pinkha

@Suite("markdownShortcut — Notion shortcut conversion")
struct MarkdownShortcutTests {

    @Test func hashSpaceProducesHeading1() {
        guard case .heading(let level, let text) = markdownShortcut(for: "# ") else {
            Issue.record("expected .heading"); return
        }
        #expect(level == 1)
        #expect(text.isEmpty)
    }

    @Test func doubleHashProducesHeading2() {
        guard case .heading(let level, _) = markdownShortcut(for: "## ") else {
            Issue.record("expected .heading"); return
        }
        #expect(level == 2)
    }

    @Test func tripleHashProducesHeading3() {
        guard case .heading(let level, _) = markdownShortcut(for: "### ") else {
            Issue.record("expected .heading"); return
        }
        #expect(level == 3)
    }

    @Test func greaterThanSpaceProducesQuote() {
        guard case .quote(let icon, _) = markdownShortcut(for: "> ") else {
            Issue.record("expected .quote"); return
        }
        #expect(icon.isEmpty)
    }

    @Test func doubleBangProducesCalloutWithEmoji() {
        guard case .quote(let icon, _) = markdownShortcut(for: "!! ") else {
            Issue.record("expected .quote"); return
        }
        #expect(icon == "💡")
    }

    @Test func bracketsProduceTodo() {
        guard case .todo(let done, _) = markdownShortcut(for: "[ ] ") else {
            Issue.record("expected .todo"); return
        }
        #expect(!done)
    }

    @Test func bracketsAlternateFormProduceTodo() {
        #expect(markdownShortcut(for: "[] ") != nil)
        guard case .todo(let done, _) = markdownShortcut(for: "[] ") else {
            Issue.record("expected .todo"); return
        }
        #expect(!done)
    }

    @Test func tripleDashProducesDivider() {
        guard case .divider = markdownShortcut(for: "---") else {
            Issue.record("expected .divider"); return
        }
    }

    @Test func emptyStringIsNotAShortcut() {
        #expect(markdownShortcut(for: "") == nil)
    }

    @Test func regularTextIsNotAShortcut() {
        #expect(markdownShortcut(for: "Bonjour") == nil)
        #expect(markdownShortcut(for: "##") == nil) // missing trailing space
        #expect(markdownShortcut(for: "[ ]") == nil) // missing trailing space
    }

    @Test func hashWithoutSpaceIsNotShortcut() {
        #expect(markdownShortcut(for: "#") == nil)
    }

    // MARK: - Lists

    @Test(arguments: ["- ", "* "])
    func dashOrStarProducesABulletedItem(prefix: String) {
        guard case .bulletedListItem(let text) = markdownShortcut(for: prefix + "pain") else {
            Issue.record("expected .bulletedListItem"); return
        }
        #expect(text.map(\.content) == ["pain"])
    }

    @Test(arguments: ["1. ", "1) "])
    func oneProducesANumberedItem(prefix: String) {
        guard case .numberedListItem(let text) = markdownShortcut(for: prefix) else {
            Issue.record("expected .numberedListItem"); return
        }
        #expect(text.isEmpty)
    }

    @Test(arguments: ["-", "-5 °C", "*gras*", "2. ", "2024. ", "1.5 ", "11. "])
    func whatOnlyLooksLikeAListStaysText(text: String) {
        #expect(markdownShortcut(for: text) == nil)
    }

    @Test func aNoBreakSpaceCountsAsASpace() {
        guard case .bulletedListItem = markdownShortcut(for: "-\u{00A0}") else {
            Issue.record("expected .bulletedListItem"); return
        }
    }

    // MARK: - Divider, as smart punctuation rewrites it

    @Test(arguments: ["---", "—-", "–-"])
    func threeHyphensProduceADividerHoweverRewritten(text: String) {
        guard case .divider = markdownShortcut(for: text) else {
            Issue.record("expected .divider"); return
        }
    }

    @Test(arguments: ["--", "—", "——", "----", "---a", "— -"])
    func otherDashesStayText(text: String) {
        #expect(markdownShortcut(for: text) == nil)
    }

    // MARK: - Only the edit that completes it

    private func typed(from previous: String, to current: String) -> TypedMarkdownShortcut? {
        typedMarkdownShortcut(from: previous, to: current,
                              spans: [InlineTextFfi(content: current, styles: [])])
    }

    @Test func completingTheShortcutConvertsAndRemembersWhatWasTyped() throws {
        let shortcut = try #require(typed(from: "-pain", to: "- pain"))
        #expect(shortcut.content == .bulletedListItem([InlineTextFfi(content: "pain", styles: [])]))
        #expect(shortcut.prefixLength == 2)
        #expect(shortcut.typed.map(\.content) == ["- pain"])
    }

    @Test func literalCharactersGivenBackByUndoStayLiteral() {
        #expect(typed(from: "- ", to: "- a") == nil)
        #expect(typed(from: "# Titre", to: "# Titres") == nil)
    }

    @Test func aRewrittenDividerIsRememberedAsThreeHyphens() throws {
        let shortcut = try #require(typed(from: "—", to: "—-"))
        #expect(shortcut.prefixLength == 2)
        #expect(shortcut.typed.map(\.content) == ["---"])
    }
}
