import SwiftUI

/// One leaf of a book, as the page turn needs to know it: where to go, and
/// what to announce while the finger is still down.
public struct LeafPageStop: Equatable, Sendable {
    public let leafId: String
    /// The row's title, already flattened to plain text. Read from the row
    /// the book is showing, so the label never decodes a whole leaf.
    public let title: String

    public init(leafId: String, title: String) {
        self.leafId = leafId
        self.title = title
    }
}

/// The leaves of a book in reading order.
///
/// From a book view, built from the rows the view already holds — its sort
/// and filter — and handed to the leaf it opens: the leaf pages through what
/// the reader just saw. From anywhere else, read from Rust in one call
/// (`leaf_book_context`): the order the book shows now (its last active view).
public struct LeafPageOrder: Equatable, Sendable {
    public let stops: [LeafPageStop]

    /// Keeps the first occurrence of each leaf. A leaf bound twice would
    /// otherwise make "next" loop between its two positions.
    public init(stops: [LeafPageStop]) {
        var seen = Set<String>()
        self.stops = stops.filter { seen.insert($0.leafId).inserted }
    }

    public static let empty = LeafPageOrder(stops: [])

    /// Whether paging makes sense from `leafId` at all: the leaf must be part
    /// of the order, and the order must hold somewhere else to go.
    public func canPage(from leafId: String) -> Bool {
        stops.count > 1 && stops.contains { $0.leafId == leafId }
    }

    /// The leaf after (`forward`) or before `leafId` — `nil` at either end of
    /// the book, or when `leafId` is not in it.
    public func neighbour(of leafId: String, forward: Bool) -> LeafPageStop? {
        guard let index = stops.firstIndex(where: { $0.leafId == leafId }) else { return nil }
        let target = forward ? stops.index(after: index) : index - 1
        return stops.indices.contains(target) ? stops[target] : nil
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
