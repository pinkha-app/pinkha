import SwiftUI
import PinkhaCore
import PinkhaFFI

/// One reader's walk from the moment a leaf is opened to the moment it is
/// left: the card it follows in Recents, and the place in every page turned.
///
/// One per `OpenedLeaf`, so the same leaf open in two tabs is two sessions.
/// Not observed: it is asked while the leaf is laid out, and publishing
/// there would start another pass.
@MainActor
public final class ReadingSession {
    private weak var recents: RecentsModel?
    private weak var pictures: CardPictures?
    /// The card that carries what is read; `nil` until the first leaf shows.
    private(set) var cardId: String?
    private var leafId: String?
    /// The card's place as this session last left it. Another one means the
    /// same card was read elsewhere meanwhile.
    private var knownStamp: String?
    /// Notes the place of the leaf on screen, for whoever is about to take
    /// it off: a page turn.
    var noteNow: () -> Void = {}

    public init() {}

    func attach(_ recents: RecentsModel?, pictures: CardPictures? = nil) {
        self.recents = recents
        self.pictures = pictures
    }

    /// The leaf leaves the screen, and this is what it showed: the card's
    /// picture. Its last changes are being saved around now, and the page
    /// already has them: the picture is labelled again once they are.
    func left(_ leaf: String, showing picture: PagePicture, look: PageLook) {
        Task { [recents, pictures, cardId] in
            guard let recents, let pictures, let cardId else { return }
            for (rank, wait) in [0, 450].enumerated() {
                try? await Task.sleep(for: .milliseconds(wait))
                recents.reload()
                guard let card = recents.card(cardId), card.leaf.id == leaf else { return }
                if rank == 0 { pictures.keep(picture, for: card, look: look) }
                else { pictures.label(picture, for: card, look: look) }
            }
        }
    }

    /// A leaf is laid out for the first time: which card carries it, and
    /// where to open it. `nil`: at the top.
    ///
    /// `isGlimpsed`: a curl shows the page without turning to it yet; the
    /// card stays where it is until `turned(to:)`.
    func arrive(at leaf: String, isGlimpsed: Bool) -> ResolvedPlaceFfi? {
        guard let api = recents?.api else { return nil }
        if isGlimpsed, let cardId {
            return (try? api.glimpseRecent(cardId: cardId, leafId: leaf)) ?? nil
        }
        guard let cardId else {
            return follow(leaf, as: try? api.openRecent(leafId: leaf))
        }
        guard leaf != leafId else {
            comeBack()
            return (try? api.glimpseRecent(cardId: self.cardId ?? cardId, leafId: leaf)) ?? nil
        }
        return follow(leaf, as: try? api.followRecent(cardId: cardId, leafId: leaf))
    }

    /// The curl went through: the card follows.
    func turned(to leaf: String) {
        guard let cardId, let api = recents?.api else { return }
        _ = follow(leaf, as: try? api.followRecent(cardId: cardId, leafId: leaf))
    }

    /// The leaf shows again as it was, behind another tab or under a page
    /// that left. Answers a place only when the card moved meanwhile.
    func reappear() -> ResolvedPlaceFfi? {
        guard let cardId, let leafId, let recents, let api = recents.api else { return nil }
        let stamp = recents.card(cardId)?.placeStamp
        let hasMoved = stamp != nil && knownStamp != nil && stamp != knownStamp
        comeBack()
        guard hasMoved else { return nil }
        knownStamp = stamp
        return (try? api.glimpseRecent(cardId: cardId, leafId: leafId)) ?? nil
    }

    func save(_ place: ReadingPlaceFfi?, in leaf: String) {
        guard let cardId, let api = recents?.api else { return }
        // Not said: the cards may have been closed while the leaf was read,
        // and the page is no worse for it.
        try? api.saveRecentPlace(cardId: cardId, leafId: leaf, place: place)
        publish()
    }

    private func comeBack() {
        guard let cardId, let leafId, let api = recents?.api else { return }
        if let card = (try? api.resumeRecent(cardId: cardId, leafId: leafId)) ?? nil { self.cardId = card }
        publish()
    }

    private func follow(_ leaf: String, as reading: RecentReadingFfi?) -> ResolvedPlaceFfi? {
        guard let reading else { return nil }
        cardId = reading.cardId
        leafId = leaf
        knownStamp = nil
        publish()
        return reading.place
    }

    /// The cards change on the next turn of the run loop: this is called
    /// from layout and from a view that leaves.
    private func publish() {
        Task { @MainActor [weak self] in
            guard let self, let recents = self.recents else { return }
            recents.reload()
            self.knownStamp = self.cardId.flatMap { recents.card($0)?.placeStamp }
        }
    }
}

private struct ReadingSessionKey: EnvironmentKey {
    static let defaultValue: ReadingSession? = nil
}

extension EnvironmentValues {
    var readingSession: ReadingSession? {
        get { self[ReadingSessionKey.self] }
        set { self[ReadingSessionKey.self] = newValue }
    }
}
