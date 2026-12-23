import Foundation
import PinkhaFFI
import PinkhaCore

// Next and previous book (#545). A link is one fact seen from two books, so
// this only ever says « `second` follows `first` » to Rust, whichever of the
// two books the user is in.

/// Which end of a book a linked book is read at.
enum BookEnd: Equatable {
    case next, previous
}

/// A link the user asked for, waiting for their answer because it would undo
/// others.
struct BookLinkReplacement: Equatable {
    let firstId: String
    let secondId: String
    let replaced: [LinkedBooksFfi]
}

/// A link refused because `leading` already leads to `reached`.
struct BookLinkLoop: Equatable {
    let leading: String
    let reached: String
}

extension BookViewModel {
    func linkedBook(at end: BookEnd) -> BookMetaFfi? {
        switch end {
        case .next: bookNeighbours?.next
        case .previous: bookNeighbours?.previous
        }
    }

    func linkedBookId(at end: BookEnd) -> String? { linkedBook(at: end)?.id }

    func loadBookLinks() {
        tryCatch(into: &errorMessage) {
            bookNeighbours = try api.bookNeighbours(bookId: bookId)
            linkableBooks = try api.listBooksSorted(key: .name, ascending: true)
                .filter { $0.id != bookId }
        }
    }

    /// Links `otherId` at `end`, or unlinks that end for `nil`. A link that
    /// would undo another waits in `linkReplacement`; one that would loop is
    /// reported in `linkLoop` and changes nothing.
    func chooseLinkedBook(_ otherId: String?, at end: BookEnd) {
        guard otherId != linkedBookId(at: end) else { return }
        guard let otherId else {
            tryCatch(into: &errorMessage) {
                switch end {
                case .next: try api.unlinkNextBook(bookId: bookId)
                case .previous: try api.unlinkPreviousBook(bookId: bookId)
                }
            }
            loadBookLinks()
            return
        }
        let (first, second) = end == .next ? (bookId, otherId) : (otherId, bookId)
        guard let effect = tryCatch(into: &errorMessage, {
            try api.bookLinkEffect(firstId: first, secondId: second)
        }) else { return }
        if effect.loops {
            linkLoop = BookLinkLoop(leading: title(of: second), reached: title(of: first))
        } else if effect.replaced.isEmpty {
            link(first, to: second)
        } else {
            linkReplacement = BookLinkReplacement(
                firstId: first, secondId: second, replaced: effect.replaced)
        }
    }

    func confirm(_ replacement: BookLinkReplacement) {
        link(replacement.firstId, to: replacement.secondId)
    }

    private func link(_ first: String, to second: String) {
        tryCatch(into: &errorMessage) {
            try api.linkBooks(firstId: first, secondId: second)
        }
        loadBookLinks()
    }

    /// This book's name as the interface shows it.
    var shownTitle: String { title(of: bookId) }

    private func title(of id: String) -> String {
        let title = id == bookId ? titlePlain : linkableBooks.first { $0.id == id }?.titlePlain
        return title.flatMap { $0.isEmpty ? nil : $0 } ?? String(localized: "Untitled")
    }
}

extension BookMetaFfi {
    var shownTitle: String {
        titlePlain.isEmpty ? String(localized: "Untitled") : titlePlain
    }
}
