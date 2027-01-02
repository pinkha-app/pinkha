import Testing
import UIKit
@testable import LeafFeature

@Suite("Choosing verses, and setting them")
struct VerseSelectionTests {
    private func selection(touching verses: Int...) -> VerseSelection {
        verses.reduce(into: VerseSelection()) { $0.touch($1) }
    }

    @Test func twoTouchesTakeEverythingBetweenThem() {
        #expect(selection(touching: 1, 4).query == "1-4")
        #expect(selection(touching: 2, 5, 9, 6).query == "6-9", "either order")
    }

    @Test func theFirstTouchTakesThatVerseAlone() {
        #expect(selection(touching: 3).query == "3", "verse 1 is only where the sheet starts")
        #expect(selection(touching: 2, 5, 9).query == "9", "a touch on a range starts again")
    }

    @Test func theRangeNeverCrosses() {
        var chosen = VerseSelection()
        chosen.start(at: 5)
        #expect(chosen.query == "5")
        chosen.end(at: 3)
        #expect(chosen.query == "3")
        #expect(chosen.contains(3) && !chosen.contains(5))
    }

    @Test(arguments: ["Georgia", "AvenirNext-Regular"])
    func transliterationsStandAsTallAsTheTextAround(font: String) throws {
        let neighbour = try #require(UIFont(name: font, size: 18))
        let hebrew = VerseTypesetter.transliterationFont(nextTo: neighbour)
        #expect(hebrew.fontName == "Literata-Italic", "the font is not in the app")
        #expect(abs(hebrew.xHeight - neighbour.xHeight) < 0.2)
    }
}
