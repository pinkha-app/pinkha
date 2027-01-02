import Foundation
import Observation
import PinkhaFFI

/// The Recents tab as Rust says it is: groups of cards, each an open leaf.
///
/// Rust owns every rule (one card per leaf in a group, what becomes active
/// when a card closes, where a card goes). This holds the last answer, so the
/// screen draws one state, and turns a gesture into a change.
@MainActor
@Observable
public final class RecentsModel {
    public private(set) var groups: [RecentGroupFfi] = []
    public private(set) var currentGroupId = ""
    public var errorMessage: String?

    @ObservationIgnored public private(set) var api: PinkhaApi?

    /// Told the leaves that have no card left after a change made here. A
    /// callback and not a value: closing the same leaf twice is two events.
    @ObservationIgnored public var onLeavesClosed: ((Set<String>) -> Void)?

    public init() {}

    /// The main group as it is before a library answers.
    private static let empty = RecentGroupFfi(
        id: "", name: "", isMain: true, cards: [], activeCardId: nil, order: .lastOpened)

    public var current: RecentGroupFfi {
        groups.first { $0.id == currentGroupId } ?? groups.first ?? Self.empty
    }

    public var allCards: [RecentCardFfi] { groups.flatMap(\.cards) }

    public func card(_ id: String) -> RecentCardFfi? {
        for group in groups {
            if let card = group.cards.first(where: { $0.id == id }) { return card }
        }
        return nil
    }

    /// Reads the cards of the library now open; none while none is.
    public func reload(from api: PinkhaApi?) {
        self.api = api
        reload()
    }

    public func reload() {
        guard let api else {
            groups = []
            currentGroupId = ""
            return
        }
        // Not an alert: a leaf opens and reads as well without its card.
        guard let read = try? api.recents() else { return }
        show(read)
    }

    private func show(_ read: RecentsFfi) {
        if groups != read.groups { groups = read.groups }
        if currentGroupId != read.currentGroupId { currentGroupId = read.currentGroupId }
    }

    public func holds(leaf id: String) -> Bool {
        groups.contains { $0.cards.contains { $0.leaf.id == id } }
    }

    // MARK: - Changes

    private func showChanged(_ after: RecentsFfi) {
        let before = Set(allCards.map(\.leaf.id))
        show(after)
        let closed = before.subtracting(allCards.map(\.leaf.id))
        if !closed.isEmpty { onLeavesClosed?(closed) }
    }

    /// Closes the cards whose time has come. `reading`, the leaf on screen,
    /// keeps its own.
    public func expire(_ rule: RecentsExpiryFfi, reading: String?) {
        guard let api, !allCards.isEmpty,
              // Not an alert: nobody asked for anything just now.
              let after = try? api.expireRecents(expiry: rule, readingLeafId: reading)
        else { return }
        showChanged(after)
    }

    /// What the change took off, for `reopen` to put back.
    @discardableResult
    public func apply(_ change: RecentChangeFfi) -> RecentsRemovalFfi? { changed(change)?.removal }

    private func changed(_ change: RecentChangeFfi) -> RecentsFfi? {
        guard let api, let after = tryCatch(into: &errorMessage, { try api.changeRecents(change: change) })
        else { return nil }
        showChanged(after)
        return after
    }

    /// How many times cards were put back: a card returns as the very view
    /// that was pushed off the screen.
    public private(set) var reopenings = 0

    public func reopen(_ removal: RecentsRemovalFfi) { undo(removal.id) }

    public func sendBack(_ relocation: RecentsRelocationFfi) { undo(relocation.id) }

    private func undo(_ id: String) {
        reopenings += 1
        guard let api else { return }
        if let after = tryCatch(into: &errorMessage, { try api.undoRecents(undoId: id) }) {
            show(after)
        }
    }

    public func sort(by order: RecentOrderFfi) {
        guard let api else { return }
        if let after = tryCatch(into: &errorMessage, { try api.sortRecents(order: order) }) {
            show(after)
        }
    }

    public func activate(_ cardId: String) { apply(.activate(cardId: cardId)) }
    @discardableResult
    public func close(_ cardIds: Set<String>) -> RecentsRemovalFfi? { apply(.closeSelection(cardIds: ordered(cardIds))) }
    @discardableResult
    public func closeOthers(than cardId: String) -> RecentsRemovalFfi? { apply(.closeOthers(cardId: cardId)) }
    @discardableResult
    public func closeAll() -> RecentsRemovalFfi? { apply(.closeAll) }
    public func setPinned(_ cardIds: Set<String>, _ pinned: Bool) {
        apply(.setPinned(cardIds: ordered(cardIds), pinned: pinned))
    }
    /// `nil` when the cards arrive on screen: there is nothing to tell.
    @discardableResult
    public func move(_ cardIds: Set<String>, toGroup groupId: String) -> RecentsRelocationFfi? {
        changed(.moveToGroup(cardIds: ordered(cardIds), groupId: groupId))?.relocation
    }
    public func duplicate(_ cardId: String, toGroup groupId: String) {
        apply(.duplicateToGroup(cardIds: [cardId], groupId: groupId))
    }
    public func addGroup(named name: String) { apply(.addGroup(name: name)) }
    /// A new group that takes `cardIds` with it. `opens`: the reader follows.
    @discardableResult
    public func addGroup(
        named name: String, moving cardIds: Set<String>, opens: Bool = false
    ) -> RecentsRelocationFfi? {
        changed(.moveToNewGroup(cardIds: ordered(cardIds), name: name, opens: opens))?.relocation
    }
    public func addGroup(named name: String, duplicating cardId: String) {
        apply(.duplicateToNewGroup(cardIds: [cardId], name: name))
    }
    public func select(group groupId: String) {
        guard groupId != currentGroupId else { return }
        apply(.selectGroup(groupId: groupId))
    }
    public func rename(group groupId: String, to name: String) {
        apply(.renameGroup(groupId: groupId, name: name))
    }
    @discardableResult
    public func delete(group groupId: String) -> RecentsRemovalFfi? { apply(.deleteGroup(groupId: groupId)) }
    public func moveGroups(from source: IndexSet, to destination: Int) {
        apply(.moveGroups(from: source.map { UInt32($0) }, destination: UInt32(destination)))
    }

    /// The cards of `ids` in the order they are shown, group after group.
    public func ordered(_ ids: Set<String>) -> [String] {
        allCards.map(\.id).filter(ids.contains)
    }

    /// The cards whose title holds `query`; `nil` when nothing is asked.
    public func matches(_ query: String) -> Set<String>? {
        guard !query.isEmpty, let api else { return nil }
        return (try? api.findRecents(query: query)).map(Set.init) ?? []
    }

    // MARK: - A card held by the finger

    /// Shows the held card at another place while the finger moves it. The
    /// move is made for good by `dropHeld`, once, when the finger lets go: a
    /// drag across the grid is one change, not thirty writes.
    public func showHeld(_ cardId: String, at destination: Int) {
        guard let group = groups.firstIndex(where: { $0.id == currentGroupId }),
              let from = groups[group].cards.firstIndex(where: { $0.id == cardId }),
              groups[group].cards.indices.contains(destination), from != destination
        else { return }
        let card = groups[group].cards.remove(at: from)
        groups[group].cards.insert(card, at: destination)
    }

    public func dropHeld(_ cardId: String) {
        guard let place = current.cards.firstIndex(where: { $0.id == cardId }) else { return }
        apply(.move(cardId: cardId, destination: UInt32(place)))
    }
}

extension RecentGroupFfi {
    /// The main group carries the name of the tab, in the reader's language.
    public var title: String { isMain ? String(localized: "Desk") : name }
}
