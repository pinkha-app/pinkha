import Foundation
import PinkhaCore
import PinkhaFFI

/// What a leaf shows under its title (#673): its row in its book, and its
/// publish date when no column of the book tells it. Rust decides which
/// column shows; `leaf_properties` gives it all in one read.
struct LeafProperties: Equatable, Sendable {
    struct Cell: Equatable, Identifiable, Sendable {
        let property: PropertyFfi
        let value: PropertyValueFfi
        let isShown: Bool
        /// The names of the rows a relation points at.
        let related: [String]

        var id: String { property.id }
    }

    struct Row: Equatable, Sendable {
        let bookId: String
        let entryId: String
        let isLocked: Bool
        let isHidden: Bool
        let cells: [Cell]
    }

    let row: Row?
    let publishedAt: String?

    static func read(leafId: String, api: PinkhaApi) throws -> LeafProperties {
        let found = try api.leafProperties(leafId: leafId)
        let decoder = JSONDecoder()
        let row = try found.row.map { row in
            Row(bookId: row.bookId, entryId: row.entryId, isLocked: row.isLocked, isHidden: row.isHidden,
                cells: try row.properties.map { cell in
                    Cell(property: try decoder.decode(PropertyFfi.self, from: Data(cell.propertyJson.utf8)),
                         value: try decoder.decode(PropertyValueFfi.self, from: Data(cell.valueJson.utf8)),
                         isShown: cell.isShown, related: cell.related)
                })
        }
        return LeafProperties(row: row, publishedAt: found.publishedAt)
    }

    var cells: [Cell] { row?.cells ?? [] }
    var shownCells: [Cell] { cells.filter(\.isShown) }
    /// The date under the title. A book that hides its properties hides it.
    var shownPublishDate: String? { row?.isHidden == true ? nil : publishedAt }
    /// How many columns wait behind « N more ».
    var moreCount: Int { row?.isHidden == true ? 0 : cells.count - shownCells.count }
    var showsNothing: Bool { shownCells.isEmpty && shownPublishDate == nil && moreCount == 0 }
}

extension LeafProperties.Cell {
    var isSelection: Bool {
        switch property.propertyType {
        case .selection, .selectionMultiple: true
        default: false
        }
    }

    /// The options the row holds, to draw as pills.
    var options: [String] {
        switch value {
        case .selection(let option?): option.isEmpty ? [] : [option]
        case .selectionMultiple(let options): options
        default: []
        }
    }

    /// The value as the reader reads it, `nil` when the cell is empty. A
    /// checkbox has no text.
    func text(locale: Locale = .current) -> String? {
        let text = switch value {
        case .date(let stored): PropertyDate(stored: stored)?.text(withWeekday: true, locale: locale) ?? stored
        case .relation: related.joined(separator: ", ")
        case .number(let number): number.formatted(.number.locale(locale))
        default: value.displayText
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }
}

extension LeafViewModel {
    func refreshProperties() {
        let read = try? LeafProperties.read(leafId: leafId, api: api)
        if read != properties { properties = read }
    }

    func addOption(_ name: String, color: String?, to column: String) {
        changeOptions { try api.addPropertyOption(bookId: $0, propertyId: column, name: name, color: color) }
    }

    func updateOption(_ option: String, name: String, color: String?, of column: String) {
        changeOptions {
            try api.updatePropertyOption(bookId: $0, propertyId: column, option: option, newName: name, color: color)
        }
    }

    func deleteOption(_ option: String, of column: String) {
        changeOptions { try api.deletePropertyOption(bookId: $0, propertyId: column, option: option) }
    }

    private func changeOptions(_ change: (_ bookId: String) throws -> Void) {
        guard let row = properties?.row else { return }
        do { try change(row.bookId) } catch { report(error) }
        refreshProperties()
    }

    /// Writes one cell of the leaf's row. Rust keeps the publish date in step
    /// when the column drives it.
    func saveProperty(id: String, value: PropertyValueFfi) {
        guard let row = properties?.row, let cell = row.cells.first(where: { $0.id == id }), cell.value != value
        else { return }
        let previous = cell.value
        do {
            let json = String(decoding: try JSONEncoder().encode(value), as: UTF8.self)
            try api.updateEntryValue(bookId: row.bookId, entryId: row.entryId, propertyId: id, valueJson: json)
            undoMgr.registerUndo(withTarget: self) { $0.saveProperty(id: id, value: previous) }
        } catch { report(error) }
        refreshProperties()
        if let meta = try? api.getLeafMeta(id: leafId) { publishedAt = meta.publishedAt }
    }
}
