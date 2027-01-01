import Foundation
import Testing
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature

/// #673: a date cell keeps its time and its form, a number is typed as the
/// reader writes numbers.
@Suite("Property cells")
struct PropertyCellTests {
    private let paris = TimeZone(identifier: "Europe/Paris")!
    private let losAngeles = TimeZone(identifier: "America/Los_Angeles")!
    private let french = Locale(identifier: "fr_FR")

    /// Read at midnight UTC, it was the day before west of Greenwich.
    @Test func aDayIsTheSameDayEverywhere() throws {
        for zone in [paris, losAngeles] {
            let date = try #require(PropertyDate(stored: "2019-09-30", zone: zone))
            #expect(!date.hasTime)
            #expect(date.text(locale: french) == "30 septembre 2019")
            #expect(date.text(withWeekday: true, locale: french) == "lundi 30 septembre 2019")
            #expect(date.stored == "2019-09-30")
        }
    }

    @Test func aMomentFromNotionKeepsItsTime() throws {
        for stored in ["2019-09-30T12:09:00.000+02:00", "2019-09-30T10:09:00.000Z", "2019-09-30T10:09:00Z"] {
            let date = try #require(PropertyDate(stored: stored, zone: paris))
            #expect(date.hasTime)
            #expect(date.text(locale: french).contains("12:09"))
            #expect(date.stored == "2019-09-30T12:09:00+02:00")
        }
    }

    @Test func aTimeWithoutZoneIsTheReadersAndStaysSo() throws {
        let date = try #require(PropertyDate(stored: "2019-09-30T12:09:00", zone: losAngeles))
        #expect(date.text(locale: french).contains("12:09"))
        #expect(date.stored == "2019-09-30T12:09:00")
    }

    @Test func movingTheDayKeepsTheTime() throws {
        var date = try #require(PropertyDate(stored: "2019-09-30T12:09:00+02:00", zone: paris))
        date.date = date.date.addingTimeInterval(86_400)
        #expect(date.stored == "2019-10-01T12:09:00+02:00")
    }

    @Test func whatIsNoDateIsNotOne() {
        #expect(PropertyDate(stored: "") == nil)
        #expect(PropertyDate(stored: "soon") == nil)
    }

    @Test func aNumberIsReadWithEitherDecimalSign() {
        #expect(PropertyNumber.parse("12,5") == 12.5)
        #expect(PropertyNumber.parse("12.5") == 12.5)
        #expect(PropertyNumber.parse("-3") == -3)
        #expect(PropertyNumber.parse("1 250") == 1250)
        #expect(PropertyNumber.parse("twelve") == nil)
        #expect(PropertyNumber.parse("inf") == nil)
    }

    @Test func aNumberIsWrittenAsItIsRead() {
        #expect(PropertyNumber.text(1250, locale: french) == "1250")
        #expect(PropertyNumber.text(12.5, locale: french) == "12,5")
        for number in [0.1, 1250, -3.75, 1e18] {
            #expect(PropertyNumber.parse(PropertyNumber.text(number, locale: french)) == number)
        }
    }

    @Test func aColumnSaysWhenItShowsAndAnOlderOneShowsWhenFilled() throws {
        let old = #"{"id":"a","name":"Date","type_":"Date"}"#
        #expect(try JSONDecoder().decode(PropertyFfi.self, from: Data(old.utf8)).inLeaf == .whenFilled)
        for shown in [ShownInLeafFfi.always, .whenFilled, .never] {
            let column = PropertyFfi(id: "a", name: "Date", propertyType: .date, inLeaf: shown)
            let copy = try JSONDecoder().decode(PropertyFfi.self, from: JSONEncoder().encode(column))
            #expect(copy == column)
        }
    }

    private func cell(_ value: PropertyValueFfi, shown: Bool = true, related: [String] = []) -> LeafProperties.Cell {
        LeafProperties.Cell(
            property: PropertyFfi(id: UUID().uuidString, name: "Column", propertyType: .text),
            value: value, isShown: shown, related: related)
    }

    @Test func aCellIsReadAsText() {
        #expect(cell(.date("2019-09-30")).text(locale: french) == "lundi 30 septembre 2019")
        #expect(cell(.date("soon")).text() == "soon")
        #expect(cell(.relation(["x"]), related: ["Tempo"]).text() == "Tempo")
        #expect(cell(.selectionMultiple(["Time", "Trust"])).text() == "Time, Trust")
        for empty in [PropertyValueFfi.empty, .text("  "), .date(""), .relation([])] {
            #expect(cell(empty).text() == nil)
        }
    }

    @Test func aBookThatHidesItsPropertiesLeavesNothingUnderTheTitle() {
        func properties(hidden: Bool) -> LeafProperties {
            LeafProperties(
                row: .init(bookId: "b", entryId: "e", isLocked: false, isHidden: hidden,
                           cells: [cell(.text("a"), shown: !hidden), cell(.empty, shown: false)]),
                publishedAt: "2019-09-30")
        }
        #expect(properties(hidden: false).moreCount == 1)
        #expect(!properties(hidden: false).showsNothing)
        #expect(properties(hidden: true).showsNothing)
        #expect(LeafProperties(row: nil, publishedAt: nil).showsNothing)
        #expect(!LeafProperties(row: nil, publishedAt: "2019-09-30").showsNothing)
    }
}
