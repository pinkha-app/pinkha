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
        if card.id != current.activeCardId {
            actions.append(CardAction(title: String(localized: "Set as reading"), symbol: "book.fill") {
                makeActive(card)
            })
        }
        actions += [
            CardAction(title: String(localized: "Copy reference"), symbol: "link") { copy(ids) },
            CardAction(
                title: card.isPinned ? String(localized: "Unpin card") : String(localized: "Pin card"),
                symbol: card.isPinned ? "pin.slash" : "pin"
            ) {
                withAnimation(settling) { recents.setPinned(ids, !card.isPinned) }
            },
            CardAction(
                title: String(localized: "Duplicate in"), symbol: "plus.square.on.square",
                kind: .submenu(destinations(others, newGroupTakes: .duplicating(card.id)) { group in
                    recents.duplicate(card.id, toGroup: group)
                })),
            CardAction(title: String(localized: "Select cards"), symbol: "checkmark.circle") {
                startSelecting(with: card.id)
            },
            CardAction(
                title: String(localized: "Move to"), symbol: "arrow.right.square",
                kind: .submenu(destinations(others, newGroupTakes: .moving(ids)) { group in
                    recents.move(ids, toGroup: group)
                })),
            CardAction(title: "", kind: .section([
                CardAction(title: String(localized: "Close card"), symbol: "xmark", kind: .destructive) { close(ids) },
                CardAction(
                    title: String(localized: "Close other cards"), symbol: "xmark.square", kind: .destructive,
                    isDisabled: current.cards.count < 2
                ) {
                    withAnimation(settling) { recents.closeOthers(than: card.id) }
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
            move(String(localized: "Move card back"), by: -1),
            move(String(localized: "Move card forward"), by: 1),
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
        withAnimation(reduceMotion ? nil : PinkhaMotion.closeRanks) { recents.close(ids) }
        lifted = nil
    }

    func closeAll() {
        withAnimation(reduceMotion ? nil : PinkhaMotion.settle) { recents.closeAll() }
    }

    func arrange(_ order: RecentOrderFfi) {
        withAnimation(reduceMotion ? nil : .spring(duration: 0.55, bounce: 0.2)) { recents.sort(by: order) }
    }

    func copy(_ ids: Set<String>) {
        let lines = recents.allCards.filter { ids.contains($0.id) }.map(reference)
        guard !lines.isEmpty else { return }
        UIPasteboard.general.string = lines.joined(separator: "\n\n")
        copies += 1
    }

    /// A leaf's name and its link: what the library itself opens.
    func reference(_ card: RecentCardFfi) -> String {
        "\(card.displayTitle)\npinkha://leaf/\(card.leaf.id)"
    }

    // MARK: - Opening

    /// The page grows from its card to the screen, then is the leaf itself,
    /// at the line the card shows.
    func enter(_ card: RecentCardFfi) {
        guard opening == nil else { return }
        guard !reduceMotion, reach.visible.contains(card.id), !card.isPinned, let frame = reach.frames[card.id] else {
            return land(card)
        }
        Task { @MainActor in
            let picture = await pictures?.fullSize(card.id) ?? pictures?.ready(card.id)
            let face = CGRect(
                x: frame.minX, y: frame.minY, width: frame.width, height: frame.width / RecentCardView.pageRatio)
            opening = Opening(picture: picture, from: face, isCovering: false)
            try? await Task.sleep(for: .milliseconds(16))
            withAnimation(PinkhaMotion.unfold) { opening?.isCovering = true }
            try? await Task.sleep(for: .milliseconds(380))
            land(card)
        }
    }

    private func land(_ card: RecentCardFfi) {
        recents.activate(card.id)
        withTransaction(.still) { path = [OpenedCard(card: card.id, leaf: card.leaf.id)] }
    }

    /// The leaf is under the page that grew: a moment later, it is all there.
    func uncover() {
        guard opening != nil else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(250))
            opening = nil
        }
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

/// A card on its way to being the page.
struct Opening {
    let picture: PagePicture?
    let from: CGRect
    var isCovering: Bool
}

struct OpeningSurface: View {
    let opening: Opening?

    var body: some View {
        if let opening {
            GeometryReader { screen in
                let full = screen.frame(in: .global)
                GrowingPage(
                    picture: opening.picture, from: opening.from.offsetBy(dx: -full.minX, dy: -full.minY),
                    to: CGRect(origin: .zero, size: full.size), progress: opening.isCovering ? 1 : 0)
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

/// One image from the card to the screen: the text gets bigger, the room
/// under the bar opens above it, and the last frame is the leaf's first.
private struct GrowingPage: View, Animatable {
    let picture: PagePicture?
    let from: CGRect
    let to: CGRect
    nonisolated var progress: CGFloat

    nonisolated var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    var body: some View {
        // The spring goes past its end; the page must not, or its text would
        // shrink back into place under the leaf.
        let part = min(max(progress, 0), 1)
        func between(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * part }
        let width = max(between(from.width, to.width), 1), height = max(between(from.height, to.height), 1)
        return Color.pinkhaSurface
            .overlay(alignment: .top) {
                if let picture { PicturedPage(picture: picture, width: width, headroom: 1 - part) }
            }
            .frame(width: width, height: height)
            .clipShape(.rect(cornerRadius: PinkhaRadius.page * (1 - part), style: .continuous))
            .position(x: between(from.midX, to.midX), y: between(from.midY, to.midY))
    }
}
