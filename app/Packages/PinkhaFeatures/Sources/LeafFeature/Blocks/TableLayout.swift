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

/// How wide each column is. The text keeps its size whatever the number of
/// columns: a table wider than the page scrolls instead of shrinking.
@MainActor
final class TableColumnWidths {
    static let padding: CGFloat = 12
    private struct Key: Hashable { let text: String; let size: CGFloat; let bold: Bool }
    private var measured: [Key: CGFloat] = [:]

    /// Each column fits its longest line, up to about 24 characters, then
    /// wraps. What is left of the page is shared between the columns.
    func widths(of table: TableFfi, font: UIFont, page: CGFloat) -> [CGFloat] {
        let narrowest = font.pointSize * 5, widest = font.pointSize * 13
        var widths = (0..<table.columnCount).map { column in
            let text = table.rows.indices.map { row in
                width(of: table.plainText(row: row, column: column), font: font, bold: row == 0)
            }.max() ?? 0
            // A formula does not wrap.
            let formulas = table.rows.indices.flatMap { table[$0, column] }.filter(\.isFormula)
                .map { Formula.inText($0.content, font: font).image.size.width + 4 }.max() ?? 0
            return max(min(max(text, narrowest), widest), formulas) + 2 * Self.padding
        }
        let spare = page - widths.reduce(0, +)
        if spare > 0 { widths = widths.map { $0 + spare / CGFloat(widths.count) } }
        return widths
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
