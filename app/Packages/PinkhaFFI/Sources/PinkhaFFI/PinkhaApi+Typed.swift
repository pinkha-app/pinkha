import Foundation

// ── Typed FFI wrappers ───────────────────────────────────────────────────────
//
// UniFFI 0.31 can't express the recursive `Block`/`Leaf` types in the
// UDL, so the FFI ships JSON strings for the full leaf, full book,
// query results, deleted entries and entry search. Every call site used to
// repeat the decode dance:
//
//     guard let json = try? api.getLeafJson(id: leafId),
//           let data = json.data(using: .utf8),
//           let doc  = try? JSONDecoder().decode(LeafFfi.self, from: data)
//     else { return }
//
// These extensions hide that boilerplate behind a typed surface. The
// `*Json` siblings stay reachable on the underlying `PinkhaApi` for any
// caller that genuinely needs the raw JSON.

public extension PinkhaApi {
    /// Full leaf (with blocks) decoded from the JSON-returning FFI.
    func getLeaf(id: String) throws -> LeafFfi {
        let json = try getLeafJson(id: id)
        return try LeafFfi.decode(fromJson: json)
    }

    /// What a link's place holds; empty when there is no such place.
    func leafSection(leafId: String, place: String) throws -> [BlockFfi] {
        let json = try leafSectionJson(leafId: leafId, place: place)
        return try JSONDecoder().decode([BlockFfi].self, from: Data(json.utf8))
    }

    /// Full book (with entries and views) decoded from the JSON-returning FFI.
    func getBook(id: String) throws -> BookFfi {
        let json = try getBookJson(id: id)
        return try BookFfi.decode(fromJson: json)
    }

    /// What binding the leaf to the book would do, its cells decoded.
    func previewBinding(bookId: String, leafId: String) throws -> LeafBindingPreview {
        let preview = try previewLeafBinding(bookId: bookId, leafId: leafId)
        let decoder = JSONDecoder()
        return LeafBindingPreview(
            alreadyBound: preview.alreadyBound,
            values: try decoder.decode(
                [String: PropertyValueFfi].self, from: Data(preview.valuesJson.utf8)),
            leftBehind: try preview.leftBehind.map { cell in
                LeafBindingPreview.LeftBehind(
                    column: cell.column,
                    value: try decoder.decode(PropertyValueFfi.self, from: Data(cell.valueJson.utf8)))
            })
    }

    /// Entries returned by a view query (filters + sorts applied server-side).
    func queryBook(bookId: String, viewId: String) throws -> [EntryFfi] {
        let json = try queryBookJson(bookId: bookId, viewId: viewId)
        return try [EntryFfi].decode(fromJson: json)
    }

    /// Same as `queryBook` but with rollup columns computed at read time.
    func queryBookWithRollups(bookId: String, viewId: String) throws -> [EntryFfi] {
        let json = try queryBookWithRollupsJson(bookId: bookId, viewId: viewId)
        return try [EntryFfi].decode(fromJson: json)
    }

    /// Case-insensitive search across the book's entries.
    func searchBookEntries(bookId: String, query: String) throws -> [EntryFfi] {
        let json = try searchBookEntriesJson(bookId: bookId, query: query)
        return try [EntryFfi].decode(fromJson: json)
    }

    /// Trashed entries of a book (newest-deleted first).
    func listDeletedEntries(bookId: String) throws -> [EntryFfi] {
        let json = try listDeletedEntriesJson(bookId: bookId)
        return try [EntryFfi].decode(fromJson: json)
    }

    /// Returns the view's entries bucketed by date. Empty array means
    /// the view has no `dateGrouping` configured ; callers should fall
    /// back to flat rendering. Pass `override` to preview a config
    /// without persisting it (e.g. from the config sheet).
    func dateGroupedQuery(
        bookId: String,
        viewId: String,
        override: DateGroupingFfi? = nil
    ) throws -> [DateGroupNodeFfi] {
        let overrideJson: String
        if let override {
            let data = try JSONEncoder().encode(override)
            overrideJson = String(data: data, encoding: .utf8) ?? ""
        } else {
            overrideJson = ""
        }
        let json = try dateGroupedQueryBookJson(
            bookId: bookId,
            viewId: viewId,
            overrideGroupingJson: overrideJson
        )
        return try [DateGroupNodeFfi].decode(fromJson: json)
    }

    /// Persists a date-grouping config onto a view, or clears it when
    /// `grouping` is `nil`.
    func setViewDateGrouping(
        bookId: String,
        viewId: String,
        grouping: DateGroupingFfi?
    ) throws {
        let json: String
        if let grouping {
            let data = try JSONEncoder().encode(grouping)
            json = String(data: data, encoding: .utf8) ?? ""
        } else {
            json = ""
        }
        try setViewDateGrouping(bookId: bookId, viewId: viewId, groupingJson: json)
    }
}

// ── Decode helper ────────────────────────────────────────────────────────────

/// Errors surfaced by the typed FFI wrappers. Always wraps a decode failure
/// in a `PinkhaError.Storage` so the existing error-alert path treats it as
/// a transient SQLite-style problem (the user can retry).
public enum TypedFfiError {
    /// Maps a JSON-decode failure to a `PinkhaError.Storage` with the
    /// underlying message — that variant is what `tryCatch` recognises as
    /// recoverable.
    public static func decodeFailure(_ underlying: Error, type: Any.Type) -> PinkhaError {
        .Storage(detail: "decode \(type): \(underlying.localizedDescription)")
    }
}

extension Decodable {
    /// Decodes `Self` from a JSON `String`. Maps both bad UTF-8 and decode
    /// failures to `PinkhaError.Storage` so callers can route them through
    /// the existing `tryCatch(into:)` / `errorAlert` path.
    static func decode(fromJson json: String) throws -> Self {
        guard let data = json.data(using: .utf8) else {
            throw PinkhaError.Storage(detail: "decode \(Self.self): JSON is not valid UTF-8")
        }
        do {
            return try JSONDecoder().decode(Self.self, from: data)
        } catch {
            throw TypedFfiError.decodeFailure(error, type: Self.self)
        }
    }
}

/// `LeafBindingPreviewFfi` with its JSON decoded.
public struct LeafBindingPreview: Equatable {
    /// A cell of the current row the new book has no column for.
    public struct LeftBehind: Equatable {
        public let column: String
        public let value: PropertyValueFfi

        public init(column: String, value: PropertyValueFfi) {
            self.column = column
            self.value = value
        }
    }

    public let alreadyBound: Bool
    /// The cells the row would start with, keyed by the new book's columns.
    public let values: [String: PropertyValueFfi]
    public let leftBehind: [LeftBehind]
}
