import SwiftUI
import PinkhaFFI

/// One leaf of a book, as the page turn needs to know it: where to go, and
/// what to announce while the finger is still down.
public struct LeafPageStop: Equatable, Sendable {
    public let leafId: String
    /// The row's title, already flattened to plain text. Read from the row
    /// the book is showing, so the label never decodes a whole leaf.
    public let title: String
    /// Set when turning to this leaf leaves the book for another one, which
    /// the page turn then names.
    public let enteredBook: LinkedBook?

    public struct LinkedBook: Equatable, Sendable {
        public let id: String
        public let title: String

        public init(id: String, title: String) {
            self.id = id
            self.title = title
        }
    }

    public init(leafId: String, title: String, enteredBook: LinkedBook? = nil) {
        self.leafId = leafId
        self.title = title
        self.enteredBook = enteredBook
    }

    init(crossing: BookCrossingFfi) {
        self.init(
            leafId: crossing.stop.leafId,
            title: crossing.stop.title,
            enteredBook: LinkedBook(id: crossing.bookId, title: crossing.bookTitle))
    }
}

/// Where the page turn goes past either end of a book: the last leaf of the
/// previous book, the first leaf of the next one. Chosen by Rust
/// (`book_crossings`), which knows the links and the order each book shows.
public struct LeafPageEnds: Equatable, Sendable {
    public let previous: LeafPageStop?
    public let next: LeafPageStop?

    public init(previous: LeafPageStop? = nil, next: LeafPageStop? = nil) {
        self.previous = previous
        self.next = next
    }

    public init(crossings: BookCrossingsFfi) {
        self.init(
            previous: crossings.previous.map(LeafPageStop.init(crossing:)),
            next: crossings.next.map(LeafPageStop.init(crossing:)))
    }

    /// A book linked to no other.
    public static let closed = LeafPageEnds()
}

/// The leaves of a book in reading order.
///
/// From a book view, built from the rows the view already holds — its sort
/// and filter — and handed to the leaf it opens: the leaf pages through what
/// the reader just saw. From anywhere else, read from Rust in one call
/// (`leaf_book_context`): the order the book shows now (its last active view).
public struct LeafPageOrder: Equatable, Sendable {
    public let bookId: String?
    public let stops: [LeafPageStop]
    public let ends: LeafPageEnds

    /// Keeps the first occurrence of each leaf. A leaf bound twice would
    /// otherwise make "next" loop between its two positions.
    public init(bookId: String? = nil, stops: [LeafPageStop], ends: LeafPageEnds = .closed) {
        var seen = Set<String>()
        self.bookId = bookId
        self.stops = stops.filter { seen.insert($0.leafId).inserted }
        self.ends = ends
    }

    func with(ends: LeafPageEnds) -> LeafPageOrder {
        LeafPageOrder(bookId: bookId, stops: stops, ends: ends)
    }

    func contains(_ leafId: String) -> Bool {
        stops.contains { $0.leafId == leafId }
    }

    public static let empty = LeafPageOrder(stops: [])

    /// Whether paging makes sense from `leafId` at all: the leaf must be part
    /// of the order, and there must be somewhere else to go, in this book or
    /// in a linked one.
    public func canPage(from leafId: String) -> Bool {
        contains(leafId) && (stops.count > 1 || ends != .closed)
    }

    /// The leaf after (`forward`) or before `leafId`, in a linked book past
    /// either end of this one — `nil` where nothing is linked, or when
    /// `leafId` is not in this order.
    public func neighbour(of leafId: String, forward: Bool) -> LeafPageStop? {
        guard let index = stops.firstIndex(where: { $0.leafId == leafId }) else { return nil }
        let target = forward ? stops.index(after: index) : index - 1
        if stops.indices.contains(target) { return stops[target] }
        return forward ? ends.next : ends.previous
    }
}

private struct LeafPageOrderKey: EnvironmentKey {
    static let defaultValue: LeafPageOrder? = nil
}

extension EnvironmentValues {
    /// The order a book view publishes for the leaves it opens. `nil`
    /// everywhere outside a book view — leaves opened there page through
    /// their book's current view instead (`OpenedLeaf`).
    public var leafPageOrder: LeafPageOrder? {
        get { self[LeafPageOrderKey.self] }
        set { self[LeafPageOrderKey.self] = newValue }
    }
}
