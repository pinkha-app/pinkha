import PinkhaComposer
import LeafFeature
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI
import UIKit

extension RecentsView {
    // MARK: - One card

    func cardActions(_ card: RecentCardFfi) -> [CardAction] {
        let ids: Set<String> = [card.id]
        let others = recents.groups.filter { $0.id != recents.current.id }
        let current = recents.current
        var actions: [CardAction] = []
        // Sorted by last opened, the leaf being read is the first one:
        // opening a leaf is the way to say it.
        if card.id != current.activeCardId, current.order != .lastOpened {
            actions.append(CardAction(title: String(localized: "Set as reading"), symbol: "book.fill") {
                makeActive(card)
            })
        }
        actions += [
            CardAction(title: String(localized: "Copy reference"), symbol: "link") { copy(ids) },
            CardAction(
                title: card.isPinned ? String(localized: "Unpin leaf") : String(localized: "Pin leaf"),
                symbol: card.isPinned ? "pin.slash" : "pin"
            ) {
                withAnimation(settling) { recents.setPinned(ids, !card.isPinned) }
            },
            CardAction(
                title: String(localized: "Duplicate in"), symbol: "plus.square.on.square",
                kind: .submenu(destinations(others, newGroupTakes: .duplicating(card.id)) { group in
                    recents.duplicate(card.id, toGroup: group)
                    if let title = recents.groups.first(where: { $0.id == group })?.title { tellAdded(to: title) }
                })),
            CardAction(title: String(localized: "Select leaves"), symbol: "checkmark.circle") {
                startSelecting(with: card.id)
            },
            CardAction(
                title: String(localized: "Move to"), symbol: "arrow.right.square",
                kind: .submenu(destinations(others, newGroupTakes: .moving(ids)) { group in
                    tell(recents.move(ids, toGroup: group))
                })),
            CardAction(title: "", kind: .section([
                CardAction(title: String(localized: "Take off the Desk"), symbol: "xmark", kind: .destructive) { close(ids) },
                CardAction(
                    title: String(localized: "Take the others off"), symbol: "xmark.square", kind: .destructive,
                    isDisabled: current.cards.count < 2
                ) {
                    tell(withAnimation(settling) { recents.closeOthers(than: card.id) })
                },
            ])),
        ]
        return actions
    }

    private func destinations(
        _ groups: [RecentGroupFfi], newGroupTakes takes: NewGroupTakes, choose: @escaping @MainActor (String) -> Void
    ) -> [CardAction] {
        groups.map { group in
            CardAction(title: group.title, symbol: "square.on.square") {
                withAnimation(settling) { choose(group.id) }
                selection = nil
            }
        } + [
            CardAction(title: "", kind: .section([
                CardAction(title: String(localized: "New group…"), symbol: "plus") { nameGroup(taking: takes) }
            ]))
        ]
    }

    func nameGroup(taking takes: NewGroupTakes) {
        newGroupTakes = takes
        isNamingGroup = true
    }

    /// What the menu holds, and what only a drag does.
    func voiceOverActions(_ card: RecentCardFfi) -> [CardAction] {
        let cards = recents.current.cards
        guard canReorder, !card.isPinned, let place = cards.firstIndex(where: { $0.id == card.id }) else {
            return cardActions(card)
        }
        func move(_ title: String, by step: Int) -> CardAction? {
            guard cards.indices.contains(place + step), !cards[place + step].isPinned else { return nil }
            return CardAction(title: title) {
                recents.apply(.move(cardId: card.id, destination: UInt32(place + step)))
            }
        }
        return [
            move(String(localized: "Move leaf back"), by: -1),
            move(String(localized: "Move leaf forward"), by: 1),
        ].compactMap { $0 } + cardActions(card)
    }

    func tapped(_ card: RecentCardFfi) {
        guard var chosen = selection else { return enter(card) }
        if chosen.remove(card.id) == nil { chosen.insert(card.id) }
        withAnimation(reduceMotion ? nil : PinkhaMotion.fast) { selection = chosen }
    }

    /// The outline is only seen going to its new card once the menu is gone.
    private func makeActive(_ card: RecentCardFfi) {
        Task { @MainActor in
            if !reduceMotion { try? await Task.sleep(for: .milliseconds(400)) }
            withAnimation(reduceMotion ? nil : PinkhaMotion.glide) { recents.activate(card.id) }
        }
    }

    // MARK: - Several

    func startSelecting(with card: String?) {
        withAnimation(settling) { selection = card.map { [$0] } ?? [] }
    }

    func endSelecting() {
        withAnimation(settling) { selection = nil }
    }

    func close(_ ids: Set<String>) {
        tell(withAnimation(reduceMotion ? nil : PinkhaMotion.closeRanks) { recents.close(ids) })
        lifted = nil
    }

    func closeAll() {
        tell(withAnimation(reduceMotion ? nil : PinkhaMotion.settle) { recents.closeAll() })
    }

    private func tell(_ removal: RecentsRemovalFfi?) {
        guard let removal else { return }
        messages?.show(.removed(removal, from: recents, settling: settling))
    }

    func tell(_ relocation: RecentsRelocationFfi?) {
        guard let relocation, let message = BriefMessage.moved(relocation, in: recents, settling: settling)
        else { return }
        messages?.show(message)
    }

    /// A second card for a leaf, in a group that is not on screen.
    func tellAdded(to group: String) {
        messages?.show(.added(to: group))
    }

    func arrange(_ order: RecentOrderFfi) {
        withAnimation(reduceMotion ? nil : .spring(duration: 0.55, bounce: 0.2)) { recents.sort(by: order) }
    }

    func copy(_ ids: Set<String>) {
        let lines = recents.allCards.filter { ids.contains($0.id) }.map(reference)
        guard !lines.isEmpty else { return }
        UIPasteboard.general.string = lines.joined(separator: "\n\n")
        copies += 1
        messages?.show(.copied)
    }

    /// A leaf's name and its link: what the library itself opens.
    func reference(_ card: RecentCardFfi) -> String {
        "\(card.displayTitle)\npinkha://leaf/\(card.leaf.id)"
    }

    // MARK: - Opening

    /// The page grows from its card to the screen, then is the leaf itself,
    /// at the line the card shows.
    func enter(_ card: RecentCardFfi) {
        guard !stage.isRunning else { return }
        guard !reduceMotion, reach.visible.contains(card.id), !card.isPinned,
              let frame = reach.frames[card.id], let window = reach.window
        else { return land(card) }
        let face = CGRect(
            x: frame.minX, y: frame.minY, width: frame.width, height: frame.width / RecentCardView.pageRatio)
        Task { @MainActor in
            let picture = await pictures?.fullSize(card.id) ?? pictures?.ready(card.id)
            stage.open(picture, from: face, in: window) { land(card) }
        }
    }

    /// The leaf opens in the Library, not here: this tab holds the cards.
    private func land(_ card: RecentCardFfi) {
        recents.activate(card.id)
        composer.pendingLanding = card.leaf.id
        composer.selectedTab = .leaves
    }

    func backToReading() {
        guard let active = recents.current.activeCardId, let card = recents.card(active) else { return goToLibrary() }
        enter(card)
    }

    /// Where the next leaf is: whichever is opened there becomes a card.
    func goToLibrary() {
        NotificationCenter.default.post(name: Composer.popHomeNotification, object: nil)
        composer.selectedTab = .leaves
    }
}
