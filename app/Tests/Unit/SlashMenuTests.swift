import Foundation
import Testing
@testable import LeafFeature
@testable import Pinkha
@testable import PinkhaRichText

@Suite("Slash menu — when `/` opens it, what it finds, what it removes")
struct SlashMenuTests {

    // MARK: - Opening

    /// Types the last character of `text`.
    private func opens(_ text: String, caret: Int? = nil) -> Bool {
        let at = caret ?? (text as NSString).length
        let previous = (text as NSString).replacingCharacters(in: NSRange(location: at - 1, length: 1), with: "")
        return slashOpensMenu(previous: previous, text: text, caret: at)
    }

    @Test func opensAtTheStartAndAfterASpace() {
        #expect(opens("/"))
        #expect(opens("bonjour /"))
        #expect(opens("ligne\n/"))
        #expect(opens("/bonjour", caret: 1))
    }

    @Test(arguments: ["et/", "https:/", "https://", "12/", "«/"])
    func staysClosedInsideAWordOrAURL(text: String) {
        #expect(!opens(text))
    }

    @Test func textAlreadyThereOrPastedDoesNotOpenIt() {
        #expect(!slashOpensMenu(previous: "/", text: "/", caret: 1))
        #expect(!slashOpensMenu(previous: "", text: "a /", caret: 3))
        // Deleting back to a slash whose menu was dismissed.
        #expect(!slashOpensMenu(previous: "/t", text: "/", caret: 1))
    }

    // MARK: - Query

    @Test func theQueryRunsFromTheSlashToTheCaret() {
        #expect(slashQuery(in: "a /tit", start: 2, caret: 6) == "tit")
        #expect(slashQuery(in: "/", start: 0, caret: 1) == "")
        #expect(slashQuery(in: "/to do", start: 0, caret: 6) == "to do")
    }

    @Test func leavingTheTokenEndsIt() {
        #expect(slashQuery(in: "a /tit", start: 2, caret: 2) == nil)
        #expect(slashQuery(in: "12 / 4", start: 3, caret: 5) == nil)
        #expect(slashQuery(in: "a tit", start: 2, caret: 5) == nil)
        #expect(slashQuery(in: "", start: 0, caret: 0) == nil)
    }

    // MARK: - Matching

    private func found(_ query: String) -> [String] {
        matchingSlashCommands(NewBlockType.slashCommands, query: query).map(\.id)
    }

    @Test func anEmptyQueryListsEveryBlockType() {
        #expect(found("") == NewBlockType.allCases.map(\.rawValue))
    }

    @Test(arguments: [
        ("titre", ["Title 1", "Title 2", "Title 3", "Title 4", "Title 5", "Title 6"]),
        ("code", ["Code block"]), ("bloc", ["Code block"]),
        ("TITLE 2", ["Title 2"]),
        ("h3", ["Title 3"]),
        ("a faire", ["To do"]), ("À FAIRE", ["To do"]), ("todo", ["To do"]), ("to-do", ["To do"]),
        ("puces", ["Bulleted list"]), ("bullet", ["Bulleted list"]),
        ("numerotee", ["Numbered list"]), ("numbered", ["Numbered list"]),
        ("liste", ["Bulleted list", "Numbered list"]),
        ("separateur", ["Divider"]), ("divider", ["Divider"]),
        ("note", ["Footnote"]), ("bas de page", ["Footnote"]), ("footnote", ["Footnote"]),
        ("encadre", ["Callout", "Titled callout"]), ("attention", ["Titled callout"]), ("citation", ["Quote"]), ("verset", ["ONT Bible verse"]),
        ("feuille", ["Leaf"]), ("leaf", ["Leaf"]), ("sous page", ["Leaf"]),
    ])
    func findsBothLanguagesWithoutAccents(query: String, ids: [String]) {
        #expect(found(query) == ids)
    }

    @Test func nothingAnswersToANonsenseQuery() {
        #expect(found("zzz").isEmpty)
        #expect(found("usr").isEmpty)
        #expect(found("!").isEmpty)
    }

    @Test func aNameStartingWithTheQueryComesBeforeALaterWord() {
        // « Photo » starts with it, « Liste à puces » only has a word that does.
        #expect(found("p") == ["Text", "Leaf", "Image", "PDF", "Bulleted list", "Footnote"])
    }

    // MARK: - Removing

    private func afterRemoval(_ text: String, start: Int, caret: Int) -> String {
        (text as NSString).replacingCharacters(
            in: slashTokenRange(in: text, start: start, caret: caret), with: "")
    }

    @Test func theTokenGoesWithTheSpaceThatOnlySeparatedIt() {
        #expect(afterRemoval("/h1", start: 0, caret: 3) == "")
        #expect(afterRemoval("bonjour /h1", start: 8, caret: 11) == "bonjour")
        #expect(afterRemoval("un /h1 deux", start: 3, caret: 6) == "un deux")
        #expect(afterRemoval("/h1bonjour", start: 0, caret: 3) == "bonjour")
        #expect(afterRemoval("un /h1deux", start: 3, caret: 6) == "un deux")
    }
}
