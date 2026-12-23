/// Where the reader is while turning pages: on which leaf, and in which
/// book.
///
/// The leaf alone does not say it. Past the end of a book the turn crosses
/// into the next one (#545), whose pages then replace those the leaf was
/// opened with — and a leaf bound to two books has its place in each.
struct LeafPagePosition: Equatable {
    private(set) var leafId: String
    /// The pages of the book crossed into; `nil` in the book the leaf was
    /// opened in, whose order belongs to whoever opened it and stays live.
    private var crossedInto: LeafPageOrder?

    init(leafId: String) {
        self.leafId = leafId
    }

    func neighbour(forward: Bool, openedIn opened: LeafPageOrder) -> LeafPageStop? {
        order(openedIn: opened).neighbour(of: leafId, forward: forward)
    }

    func canPage(openedIn opened: LeafPageOrder) -> Bool {
        order(openedIn: opened).canPage(from: leafId)
    }

    /// The position after turning to `stop`.
    ///
    /// - Parameter readBook: the pages of a book, read when the turn enters
    ///   it. Its own neighbours come with it, so a chain is discovered one
    ///   book at a time. `nil` (a failed read) leaves the reader on the leaf,
    ///   with nowhere to turn.
    func turned(
        to stop: LeafPageStop,
        openedIn opened: LeafPageOrder,
        readBook: (_ leafId: String, _ bookId: String) -> LeafPageOrder?
    ) -> LeafPagePosition {
        var arrived = self
        arrived.leafId = stop.leafId
        if let book = stop.enteredBook {
            let isBack = book.id == opened.bookId && opened.contains(stop.leafId)
            arrived.crossedInto = isBack ? nil : readBook(stop.leafId, book.id) ?? .empty
        }
        return arrived
    }

    private func order(openedIn opened: LeafPageOrder) -> LeafPageOrder {
        crossedInto ?? opened
    }
}
