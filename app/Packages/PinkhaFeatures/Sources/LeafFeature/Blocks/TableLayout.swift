import UIKit
import PinkhaFFI
import PinkhaRichText

/// A place in a table. Row 0 is the header.
struct TableCell: Hashable {
    var row: Int
    var column: Int
}

/// What moving through a table with Return and the arrow keys means.
enum TableNavigation {
    /// The cell after `cell`, in reading order; `nil` after the last one.
    static func next(after cell: TableCell, in table: TableFfi) -> TableCell? {
        if cell.column + 1 < table.columnCount { return TableCell(row: cell.row, column: cell.column + 1) }
        guard cell.row + 1 < table.rows.count else { return nil }
        return TableCell(row: cell.row + 1, column: 0)
    }

    static func previous(before cell: TableCell, in table: TableFfi) -> TableCell? {
        if cell.column > 0 { return TableCell(row: cell.row, column: cell.column - 1) }
        guard cell.row > 0 else { return nil }
        return TableCell(row: cell.row - 1, column: table.columnCount - 1)
    }

    /// Where writing starts when the table takes the keyboard: its first blank
    /// cell, or the first one of a full table.
    static func entry(in table: TableFfi) -> TableCell {
        for (row, cells) in table.rows.enumerated() {
            if let column = cells.firstIndex(where: { $0.allSatisfy(\.content.isEmpty) }) {
                return TableCell(row: row, column: column)
            }
        }
        return TableCell(row: 0, column: 0)
    }

    /// `cell` brought back inside a table that has shrunk (an undo).
    static func clamped(_ cell: TableCell, to table: TableFfi) -> TableCell {
        TableCell(row: min(cell.row, table.rows.count - 1), column: min(cell.column, table.columnCount - 1))
    }
}

/// How wide each column is. A table is seen whole as long as no word is cut:
/// its columns narrow and their text wraps. The text keeps its size: with more
/// columns than that, the table scrolls.
@MainActor
final class TableColumnWidths {
    static let padding: CGFloat = 12
    private struct Key: Hashable { let text: String; let size: CGFloat; let bold: Bool }
    private var measured: [Key: CGFloat] = [:]
    private var measuredWords: [Key: CGFloat] = [:]

    /// Each column fits its longest line, up to about 24 characters, then
    /// wraps. What is left of the page is shared between the columns.
    func widths(of table: TableFfi, font: UIFont, page: CGFloat, padding: CGFloat = padding) -> [CGFloat] {
        let narrowest = font.pointSize * 5, widest = font.pointSize * 13
        var widths = (0..<table.columnCount).map { column in
            let text = table.rows.indices.map { row in
                width(of: table.plainText(row: row, column: column), font: font, bold: row == 0)
            }.max() ?? 0
            // A formula does not wrap.
            let formulas = table.rows.indices.flatMap { table[$0, column] }.filter(\.isFormula)
                .map { Formula.inText($0.content, font: font).image.size.width + 4 }.max() ?? 0
            return max(min(max(text, narrowest), widest), formulas) + 2 * padding
        }
        let spare = page - widths.reduce(0, +)
        if spare > 0 { widths = widths.map { $0 + spare / CGFloat(widths.count) } }
        guard spare < 0, page > 0 else { return widths }
        let narrow = zip(widths, leastWidths(of: table, font: font, padding: padding)).map { min($0, $1) }
        let room = page - narrow.reduce(0, +), wanted = zip(widths, narrow).map { $0 - $1 }.reduce(0, +)
        guard room >= 0, wanted > 0 else { return widths }
        // What is left goes to the columns that had the most to say.
        return zip(widths, narrow).map { $1 + ($0 - $1) * room / wanted }
    }

    /// The font in which the whole table fits the page, for a picture: nobody
    /// can scroll it.
    func fontShowingAll(of table: TableFfi, font: UIFont, page: CGFloat) -> (font: UIFont, padding: CGFloat) {
        guard page > 0 else { return (font, Self.padding) }
        var fitting = font
        var padding: CGFloat { Self.padding * fitting.pointSize / font.pointSize }
        while fitting.pointSize > font.pointSize * 0.3,
              widths(of: table, font: fitting, page: page, padding: padding).reduce(0, +) > page + 0.5 {
            fitting = fitting.withSize(fitting.pointSize * 0.93)
        }
        return (fitting, padding)
    }

    /// Under this, a column would cut a word.
    private func leastWidths(of table: TableFfi, font: UIFont, padding: CGFloat) -> [CGFloat] {
        (0..<table.columnCount).map { column in
            let words = table.rows.indices.map { longestWord(of: table.plainText(row: $0, column: column), font: font) }
            let formulas = table.rows.indices.flatMap { table[$0, column] }.filter(\.isFormula)
                .map { Formula.inText($0.content, font: font).image.size.width + 4 }
            return max(font.pointSize * 2, (words + formulas).max() ?? 0) + 2 * padding
        }
    }

    private func longestWord(of text: String, font: UIFont) -> CGFloat {
        let key = Key(text: text, size: font.pointSize, bold: true)
        if let known = measuredWords[key] { return known }
        let widest = Set(text.split(whereSeparator: \.isWhitespace)).map { width(of: String($0), font: font, bold: true) }.max() ?? 0
        measuredWords[key] = widest
        return widest
    }

    private func width(of text: String, font: UIFont, bold: Bool) -> CGFloat {
        guard !text.isEmpty else { return 0 }
        let key = Key(text: text, size: font.pointSize, bold: bold)
        if let known = measured[key] { return known }
        let face = fontWithTraits(font, bold: true, italic: false)
        let size = (text as NSString).boundingRect(
            with: CGSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude),
            options: .usesLineFragmentOrigin, attributes: [.font: face], context: nil)
        // Rounded up, plus the caret: a width short by a hair wraps the word.
        let width = ceil(size.width) + 4
        measured[key] = width
        return width
    }
}
