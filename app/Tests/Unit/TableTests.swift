import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

private func filled(_ rows: [[String]]) -> TableFfi {
    var table = TableFfi.blank(columns: rows[0].count, rows: rows.count)
    for (row, cells) in rows.enumerated() {
        for (column, text) in cells.enumerated() where !text.isEmpty {
            table[row, column] = [InlineTextFfi(content: text, styles: [])]
        }
    }
    return table
}

@Suite("Table — moving with Return and the arrows")
struct TableNavigationTests {
    private let table = TableFfi.blank(columns: 2, rows: 2)

    @Test func returnReadsAcrossThenDownAndStopsAtTheEnd() {
        var visited = [TableCell(row: 0, column: 0)]
        while let next = TableNavigation.next(after: visited[visited.count - 1], in: table) { visited.append(next) }
        #expect(visited == [TableCell(row: 0, column: 0), TableCell(row: 0, column: 1),
                            TableCell(row: 1, column: 0), TableCell(row: 1, column: 1)])
        var back = [visited[3]]
        while let previous = TableNavigation.previous(before: back[back.count - 1], in: table) { back.append(previous) }
        #expect(back == visited.reversed())
    }

    @Test func writingStartsInTheFirstBlankCell() {
        #expect(TableNavigation.entry(in: table) == TableCell(row: 0, column: 0))
        #expect(TableNavigation.entry(in: filled([["a", "b"], ["", ""]])) == TableCell(row: 1, column: 0))
        #expect(TableNavigation.entry(in: filled([["a"]])) == TableCell(row: 0, column: 0))
    }

    @Test func aCellThatIsGoneBecomesTheNearestOne() {
        #expect(TableNavigation.clamped(TableCell(row: 5, column: 7), to: table) == TableCell(row: 1, column: 1))
    }
}

@MainActor
@Suite("Table — column widths")
struct TableColumnWidthsTests {
    private let font = UIFont.systemFont(ofSize: 17)

    @Test func aNarrowTableFillsThePage() {
        let widths = TableColumnWidths().widths(of: .blank(), font: font, page: 350)
        #expect(widths.reduce(0, +) == 350)
    }

    @Test func aWideTableGoesPastThePageInsteadOfShrinking() {
        let long = String(repeating: "word ", count: 40)
        let table = filled([Array(repeating: "H", count: 6), Array(repeating: long, count: 6)])
        let widths = TableColumnWidths().widths(of: table, font: font, page: 350)
        #expect(widths.reduce(0, +) > 350)
        #expect(widths.allSatisfy { $0 >= 85 }, "every column stays readable")
        #expect(widths.allSatisfy { $0 <= 17 * 13 + 24 }, "a long text wraps")
    }

    @Test func aTableIsSeenWholeWhenNoWordIsCut() {
        let long = "Pinch the tips so that the plant branches out"
        let table = filled([["Plant", "Height", "Light", "Notes"], ["Basil", "40 cm", "Full sun", long]])
        let widths = TableColumnWidths().widths(of: table, font: font, page: 362)
        #expect(abs(widths.reduce(0, +) - 362) < 0.5)
        #expect(widths[3] == widths.max(), "the longest text has the most room")
        let bold = UIFont.boldSystemFont(ofSize: 17)
        for (width, word) in zip(widths, ["Plant", "Height", "Light", "branches"]) {
            let text = (word as NSString).size(withAttributes: [.font: bold]).width
            #expect(width - 2 * TableColumnWidths.padding >= text, "\(word) is cut")
        }
    }

    @Test func aPictureShowsEveryColumn() {
        let table = filled([Array(repeating: "Header", count: 9), Array(repeating: "some words", count: 9)])
        let widths = TableColumnWidths()
        #expect(widths.widths(of: table, font: font, page: 362).reduce(0, +) > 362)
        let smaller = widths.fontShowingAll(of: table, font: font, page: 362)
        #expect(smaller.font.pointSize < 17)
        #expect(widths.widths(of: table, font: smaller.font, page: 362, padding: smaller.padding).reduce(0, +) <= 362.5)
    }

    @Test func columnsGrowWithTheText() {
        let table = filled([["A header", "B"], ["x", "y"], ["x", "y"], ["x", "y"]])
        let small = TableColumnWidths().widths(of: table, font: font, page: 0)
        let large = TableColumnWidths().widths(of: table, font: .systemFont(ofSize: 40), page: 0)
        #expect(zip(small, large).allSatisfy { $0 < $1 })
    }
}

@Suite("Table — what Rust stores")
struct TableCodingTests {
    @Test func theJSONIsSerdes() throws {
        let content = BlockContentFfi.table(filled([["a", ""]]))
        let data = try JSONEncoder().encode(content)
        let expected = #"{"Table":{"alignments":["Natural","Natural"],"rows":[[[{"content":"a","styles":[]}],[]]]}}"#
        #expect(try JSONSerialization.jsonObject(with: data) as? NSDictionary
                == JSONSerialization.jsonObject(with: Data(expected.utf8)) as? NSDictionary)
        #expect(try JSONDecoder().decode(BlockContentFfi.self, from: data) == content)
        #expect(!content.canChangeKind, "a change of type would lose the grid")
    }

    @Test func rustChangesTheShape() throws {
        let table = filled([["a", "b"]])
        #expect(try table.edited(.insertColumn(at: 1)) == filled([["a", "", "b"]]))
        #expect(try table.edited(.deleteRow(at: 0)) == nil, "the last row stays")
        #expect(try table.edited(.alignColumn(column: 1, alignment: .right))?.alignments == [.natural, .right])
        #expect(try TableFfi.started(by: "| a | b |") == filled([["a", "b"], ["", ""]]))
        #expect(try TableFfi.started(by: "a | b") == nil)
    }
}
