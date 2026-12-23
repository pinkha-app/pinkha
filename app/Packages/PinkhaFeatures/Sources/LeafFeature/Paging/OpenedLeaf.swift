import SwiftUI
import PinkhaCore
import PinkhaFFI

/// How a leaf opens: turning the pages of its book, or on its own.
public enum LeafOpening: Equatable, Sendable {
    /// A leaf no book binds, or the only leaf of its book: a bare `LeafView`.
    case alone
    /// A leaf of a book: a `LeafPager` over this order.
    case paged(LeafPageOrder)

    /// The rule every entry point follows.
    ///
    /// Opened from a book view, the leaf pages through what that view shows
    /// (`bookOrder`) — its sort and its filter, as the reader just saw them.
    /// Opened from anywhere else, it pages through the book it is bound to,
    /// in the order that book shows now (`boundBook`, asked to Rust only
    /// when the first answer does not settle it). With nowhere to go, it
    /// opens alone, exactly as a loose leaf.
    public static func decide(
        leafId: String,
        bookOrder: LeafPageOrder?,
        boundBook: () -> LeafPageOrder?
    ) -> LeafOpening {
        if let bookOrder, bookOrder.canPage(from: leafId) { return .paged(bookOrder) }
        if let order = boundBook(), order.canPage(from: leafId) { return .paged(order) }
        return .alone
    }
}

extension LeafPageOrder {
    /// The order Rust reads for a leaf opened outside its book.
    public init(context: LeafBookContextFfi) {
        self.init(
            bookId: context.bookId,
            stops: context.stops.map { LeafPageStop(leafId: $0.leafId, title: $0.title) },
            ends: LeafPageEnds(crossings: context.crossings))
    }

    /// The pages of the book `leafId` is bound to — `nil` for a loose leaf.
    /// A failed read opens the leaf alone rather than not at all.
    public static func bound(leafId: String, api: PinkhaApi) -> LeafPageOrder? {
        guard let context = try? api.leafBookContext(leafId: leafId) else { return nil }
        return LeafPageOrder(context: context)
    }

    /// The pages of `bookId`, the book a page turn enters at `leafId`.
    static func entered(leafId: String, bookId: String, api: PinkhaApi) -> LeafPageOrder? {
        guard let context = try? api.leafContextInBook(leafId: leafId, bookId: bookId) else { return nil }
        return LeafPageOrder(context: context)
    }
}

/// The one way to open a leaf.
///
/// Every entry point — a book view's rows, the Library home and its recents,
/// a shelf, Search, a sub-page or mention link, a `pinkha://leaf/` link, the
/// tab switcher — pushes this view, never `LeafView` or `LeafPager` directly,
/// so a leaf bound to a book turns its pages wherever it was opened from.
///
/// The decision is taken once, when the destination is first drawn, and kept:
/// switching between `LeafView` and `LeafPager` afterwards would remount the
/// editor under the reader's fingers. A `NavigationLink(destination:)` builds
/// this struct for every row on screen, so nothing here may cost anything
/// before `body` — the Rust read happens there, once per opening.
public struct OpenedLeaf: View {
    @Environment(TabManager.self) private var tabManager
    @Environment(RecentsModel.self) private var recents: RecentsModel?
    @Environment(CardPictures.self) private var pictures: CardPictures?

    private let leafId: String
    private let api: PinkhaApi
    private let bookOrder: LeafPageOrder?
    private let onDisappear: (() -> Void)?
    private let scrollToBlockId: String?

    @State private var memo = OpeningMemo()
    @State private var session = ReadingSession()

    /// - Parameter bookOrder: what the book view the leaf is opened from
    ///   shows; `nil` from anywhere else.
    public init(
        leafId: String,
        api: PinkhaApi,
        bookOrder: LeafPageOrder? = nil,
        onDisappear: (() -> Void)? = nil,
        scrollToBlockId: String? = nil
    ) {
        self.leafId = leafId
        self.api = api
        self.bookOrder = bookOrder
        self.onDisappear = onDisappear
        self.scrollToBlockId = scrollToBlockId
    }

    public var body: some View {
        let vm = tabManager.open(leafId: leafId, api: api)
        let _ = session.attach(recents, pictures: pictures)
        Group {
            switch memo.opening(leafId: leafId, bookOrder: bookOrder, api: api) {
            case .paged(let order):
                LeafPager(startVM: vm, order: order, onDisappear: onDisappear, scrollToBlockId: scrollToBlockId)
            case .alone:
                LeafView(vm: vm, onDisappear: onDisappear, scrollToBlockId: scrollToBlockId)
            }
        }
        .environment(\.readingSession, session)
    }
}

/// Remembers how a leaf was opened. A plain class, not observed: reading and
/// filling it from `body` publishes nothing, so it cannot start an update
/// loop.
@MainActor
final class OpeningMemo {
    private var decided: LeafOpening?
    private var followsBookView = false
    /// Where the ends of the book view's order lead: the view knows its own
    /// rows, not the books linked to it.
    private var bookViewEnds = LeafPageEnds.closed

    func opening(leafId: String, bookOrder: LeafPageOrder?, api: PinkhaApi) -> LeafOpening {
        if let decided {
            // A book view's order stays live, as it did before this type: a
            // row renamed or re-sorted behind the leaf is paged in its new
            // place.
            if followsBookView, let bookOrder { return .paged(bookOrder.with(ends: bookViewEnds)) }
            return decided
        }
        if let bookId = bookOrder?.bookId, bookOrder?.contains(leafId) == true,
           let crossings = try? api.bookCrossings(bookId: bookId) {
            bookViewEnds = LeafPageEnds(crossings: crossings)
        }
        let bookOrder = bookOrder?.with(ends: bookViewEnds)
        let opening = LeafOpening.decide(leafId: leafId, bookOrder: bookOrder) {
            LeafPageOrder.bound(leafId: leafId, api: api)
        }
        decided = opening
        if let bookOrder, opening == .paged(bookOrder) { followsBookView = true }
        return opening
    }
}
