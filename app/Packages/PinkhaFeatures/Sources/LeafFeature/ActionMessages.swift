import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

// The actions whose effect is not on screen (#824): each one says what it did,
// and « Undo » puts back what the gesture changed, nothing else. The words are
// in `BriefWordings`.

extension PinkhaStore {
    /// Sends one leaf to the Compost from where nothing asks first.
    public func compost(leaf id: String, telling messages: BriefMessages?) {
        guard delete(id: id) else { return }
        messages?.show(
            .composted { [weak self] in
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
            .moved(toShelf: name(ofShelf: shelf)) { [weak self] in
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
            .moved(toShelf: name(ofShelf: parent)) { [weak self] in
                withAnimation { _ = self?.moveShelf(id: id, newParentId: former) }
            })
    }

    private func name(ofShelf id: String?) -> String? {
        id.flatMap { id in listShelves().first { $0.id == id }?.name }
    }
}
