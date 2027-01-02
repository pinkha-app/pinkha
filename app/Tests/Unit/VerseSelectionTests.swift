import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature

@Suite("Choosing verses, and setting them")
struct VerseSelectionTests {
    private func selection(touching verses: Int...) -> VerseSelection {
        verses.reduce(into: VerseSelection()) { $0.toggle($1) }
    }

    @Test func aTouchTicksAndASecondOneUnticks() {
        #expect(VerseSelection().isEmpty)
        #expect(selection(touching: 3).query == "3")
        #expect(selection(touching: 3, 3).isEmpty)
        #expect(selection(touching: 2, 5, 9, 5).query == "2,9", "the others do not move")
    }

    @Test func versesInARowAreWrittenByTheirEnds() {
        let chosen = selection(touching: 7, 3, 1, 2)
        #expect(chosen.query == "1-3,7")
        #expect(chosen.label == "1-3, 7")
    }

    @Test func aHeldFingerTakesWhatItCrossesAndGivesItBack() {
        let before = selection(touching: 2, 9)
        let sweep = VerseSweep(from: 4, in: before)
        #expect(sweep.selection(upTo: 6).query == "2,4-6,9")
        #expect(sweep.selection(upTo: 1).query == "1-4,9")
        #expect(sweep.selection(upTo: 4).query == "2,4,9", "going back gives the others back")
    }

    @Test func aHeldFingerOnATickedVerseUnticks() {
        let sweep = VerseSweep(from: 3, in: selection(touching: 1, 2, 3, 4, 5))
        #expect(sweep.selection(upTo: 4).query == "1-2,5")
    }

    @Test func aQuotedPassageOpensOnItsVerses() {
        let passage = VersePassageFfi(
            bookTitle: "Bereshit", bookFrench: nil, unitNumber: 1,
            verses: [4, 5, 9].map { PassageVerseFfi(n: $0, runs: []) }, fingerprint: "f")
        #expect(passage.label == "Bereshit 1:4-5, 9")
        #expect(VerseSelection(of: passage).query == "4-5,9")
    }

    @Test(arguments: ["Georgia", "AvenirNext-Regular"])
    func transliterationsStandAsTallAsTheTextAround(font: String) throws {
        let neighbour = try #require(UIFont(name: font, size: 18))
        let hebrew = VerseTypesetter.transliterationFont(nextTo: neighbour)
        #expect(hebrew.fontName == "Literata-Italic", "the font is not in the app")
        #expect(abs(hebrew.xHeight - neighbour.xHeight) < 0.2)
    }
}
