import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

// The words said after an action whose effect is not on screen (#824). Each
// « Undo » puts back what the gesture changed, and nothing else.

extension BriefMessage {
    public static var copied: BriefMessage {
        BriefMessage(String(localized: "brief.copied", defaultValue: "Copied"), systemImage: "doc.on.doc")
    }

    public static var restored: BriefMessage {
        BriefMessage(
            String(localized: "brief.restored", defaultValue: "Restored"), systemImage: "arrow.uturn.backward")
    }

    /// Into a book, or into a group of the Desk.
    public static func added(to name: String) -> BriefMessage {
        BriefMessage(String(localized: "Added to “\(name)”"), systemImage: "checkmark")
    }
}

extension PinkhaStore {
    /// Sends one leaf to the Compost from where nothing asks first.
    public func compost(leaf id: String, telling messages: BriefMessages?) {
        guard delete(id: id) else { return }
        messages?.show(
            BriefMessage(String(localized: "In the compost"), systemImage: "trash") { [weak self] in
                withAnimation { _ = self?.restoreLeaf(id: id) }
            })
    }

    /// `shelf` is `nil` for the Library.
    public func move(leaf id: String, toShelf shelf: String?, telling messages: BriefMessages?) {
        let leaf = api.flatMap { try? $0.getLeafMeta(id: id) }
        guard moveLeafToShelf(leafId: id, shelfId: shelf) else { return }
        guard let leaf, leaf.shelfId != shelf else { return }
        let former = leaf.shelfId
        messages?.show(
            .moved(to: name(ofShelf: shelf)) { [weak self] in
                withAnimation { _ = self?.moveLeafToShelf(leafId: id, shelfId: former) }
            })
    }

    /// `parent` is `nil` for the Library.
    public func move(shelf id: String, under parent: String?, telling messages: BriefMessages?) {
        let shelf = listShelves().first { $0.id == id }
        guard moveShelf(id: id, newParentId: parent) else { return }
        guard let shelf, shelf.parentId != parent else { return }
        let former = shelf.parentId
        messages?.show(
            .moved(to: name(ofShelf: parent)) { [weak self] in
                withAnimation { _ = self?.moveShelf(id: id, newParentId: former) }
            })
    }

    private func name(ofShelf id: String?) -> String? {
        id.flatMap { id in listShelves().first { $0.id == id }?.name }
    }
}

extension BriefMessage {
    /// `shelf` is `nil` for the Library.
    fileprivate static func moved(to shelf: String?, undo: @escaping @MainActor () -> Void) -> BriefMessage {
        let text =
            if let shelf {
                String(localized: "Moved to “\(shelf)”")
            } else {
                String(localized: "Moved to the Library")
            }
        return BriefMessage(text, systemImage: "arrow.uturn.right", undo: undo)
    }
}
