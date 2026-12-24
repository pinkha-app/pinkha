import Foundation

/// Rich text in rows and columns. Mirrors Rust `Table`: always rectangular,
/// the first row being the header, which may be blank.
///
/// Rust owns the shape: rows and columns change through `edited(_:)`. Only
/// the text of a cell is replaced here, as it is typed.
public struct TableFfi: Codable, Equatable, Sendable {
    public enum Alignment: String, Codable, CaseIterable, Sendable {
        case natural = "Natural"
        case left = "Left"
        case center = "Center"
        case right = "Right"

        public var ffi: ColumnAlignmentFfi {
            switch self {
            case .natural: return .natural
            case .left:    return .left
            case .center:  return .center
            case .right:   return .right
            }
        }
    }

    public private(set) var alignments: [Alignment]
    public private(set) var rows: [[[InlineTextFfi]]]

    /// A blank header, and blank rows below it.
    public static func blank(columns: Int = 2, rows: Int = 3) -> TableFfi {
        TableFfi(alignments: Array(repeating: .natural, count: columns),
                 rows: Array(repeating: Array(repeating: [], count: columns), count: rows))
    }

    public var columnCount: Int { alignments.count }

    public subscript(row: Int, column: Int) -> [InlineTextFfi] {
        get { rows[row][column] }
        set { rows[row][column] = newValue }
    }

    public func plainText(row: Int, column: Int) -> String {
        rows[row][column].map(\.content).joined()
    }

    /// The table after `edit`, or `nil` when it does not fit it.
    public func edited(_ edit: TableEditFfi) throws -> TableFfi? {
        let json = String(decoding: try JSONEncoder().encode(self), as: UTF8.self)
        return try Self.decoded(try editTable(tableJson: json, edit: edit))
    }

    /// The table a line typed as `| a | b |` starts.
    public static func started(by line: String) throws -> TableFfi? {
        try decoded(try tableFromHeader(line: line))
    }

    private static func decoded(_ json: String?) throws -> TableFfi? {
        try json.map { try JSONDecoder().decode(TableFfi.self, from: Data($0.utf8)) }
    }
}

public extension BlockContentFfi {
    /// The block as Markdown, to copy it.
    func markdown() throws -> String {
        try contentMarkdown(contentJson: String(decoding: try JSONEncoder().encode(self), as: UTF8.self))
    }
}
