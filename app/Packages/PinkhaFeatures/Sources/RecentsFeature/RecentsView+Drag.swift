import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI
import UIKit

/// The card under the finger: it is lifted without its title, the others make
/// room as it passes, the page scrolls when it nears an edge, and it lands on
/// the place it was given.
extension RecentsView {
    func beginDragging(_ card: String) {
        guard dragging != card else { return }
        dragging = card
        dragOrigin = reach.frames[card]
        landing = nil
        isHeldCardDropped = false
    }

    /// The page of the card, drawn once for the drag or the menu to raise.
    func liftImage(of card: RecentCardFfi) -> UIImage? {
        let renderer = ImageRenderer(
            content: RecentCardView(
                card: card, isSelected: nil, isActive: recents.current.activeCardId == card.id,
                showsActive: selection == nil, isLiftImage: true)
                .frame(width: reach.frames[card.id]?.width ?? Self.minimumCardWidth)
                .environment(\.self, environment))
        renderer.scale = displayScale
        return renderer.uiImage
    }

    /// The centre of a card's page, in the window: not the card's, whose
    /// title hangs below.
    func faceCenter(of card: String) -> CGPoint? {
        reach.frames[card].map {
            CGPoint(x: $0.midX, y: $0.minY + $0.width / RecentCardView.pageRatio / 2)
        }
    }

    /// Gives the held card the place its own centre is nearest to. Four times
    /// a second at most: cards on their way would be measured in between.
    func moveHeldCard(fingerAt finger: CGPoint) {
        guard let held = dragging else { return }
        if let swapped = reach.swappedAt, ContinuousClock.now - swapped < .milliseconds(250) { return }
        let center = CGPoint(x: finger.x + reach.grab.width, y: finger.y + reach.grab.height)
        func distance(_ card: RecentCardFfi) -> CGFloat {
            guard reach.visible.contains(card.id), let slot = faceCenter(of: card.id) else { return .infinity }
            return hypot(slot.x - center.x, slot.y - center.y)
        }
        let cards = recents.current.cards
        guard let nearest = cards.filter({ !$0.isPinned }).min(by: { distance($0) < distance($1) }),
              nearest.id != held, let place = cards.firstIndex(where: { $0.id == nearest.id })
        else { return }
        reach.swappedAt = .now
        withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) { recents.showHeld(held, at: place) }
    }

    // MARK: - Scrolling at the edges

    private static var edgeZone: CGFloat { 72 }
    private static var fastestScroll: CGFloat { 1200 }

    /// Points per second, growing with the square of the depth in the zone.
    private func edgeSpeed() -> CGFloat {
        guard let finger = reach.finger, let viewport = reach.viewports[recents.current.id] else { return 0 }
        let zone = Self.edgeZone
        if finger.y < viewport.minY + zone {
            let depth = min(1, (viewport.minY + zone - finger.y) / zone)
            return -Self.fastestScroll * depth * depth
        }
        if finger.y > viewport.maxY - zone {
            let depth = min(1, (finger.y - (viewport.maxY - zone)) / zone)
            return Self.fastestScroll * depth * depth
        }
        return 0
    }

    func autoscrollIfNeeded() {
        guard reach.autoscroll == nil, edgeSpeed() != 0 else { return }
        reach.autoscroll = Task { @MainActor in
            var previous = ContinuousClock.now
            while !Task.isCancelled, dragging != nil {
                try? await Task.sleep(for: .milliseconds(16))
                let now = ContinuousClock.now
                let elapsed = (now - previous) / .seconds(1)
                previous = now
                let page = recents.current.id
                let speed = edgeSpeed()
                guard speed != 0, let geometry = reach.scrolls[page] else { break }
                let current = geometry.contentOffset.y + geometry.contentInsets.top
                let highest = max(0, geometry.contentSize.height - geometry.containerSize.height)
                let next = min(max(current + speed * CGFloat(elapsed), 0), highest)
                guard next != current else { break }
                var position = pageScrolls[page] ?? ScrollPosition()
                position.scrollTo(y: next)
                pageScrolls[page] = position
                if let finger = reach.finger { moveHeldCard(fingerAt: finger) }
            }
            reach.autoscroll = nil
        }
    }

    // MARK: - Letting go

    func dropHeldCard() {
        guard let card = dragging, !isHeldCardDropped else { return }
        reach.stopAutoscroll()
        isHeldCardDropped = true
        recents.dropHeld(card)
        returnTitle(of: card)
    }

    /// The title waits where the card was taken from, then joins it.
    private func returnTitle(of card: String) {
        guard let origin = dragOrigin, let now = reach.frames[card], !reduceMotion else { return }
        withTransaction(.still) {
            landing = (card, CGSize(width: origin.minX - now.minX, height: origin.minY - now.minY))
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(250))
            guard landing?.card == card else { return }
            withAnimation(.spring(duration: 0.2, bounce: 0)) { landing = nil }
        }
    }

    /// The lifted picture has landed: the card shows again, in its place.
    func endDragging(of card: String? = nil) {
        guard let held = dragging, card == nil || card == held else { return }
        reach.stopAutoscroll()
        if !isHeldCardDropped {
            recents.dropHeld(held)
            returnTitle(of: held)
        }
        withTransaction(.still) {
            dragging = nil
            dragOrigin = nil
            isHeldCardDropped = false
        }
    }
}

extension Transaction {
    static var still: Transaction {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        return transaction
    }
}
