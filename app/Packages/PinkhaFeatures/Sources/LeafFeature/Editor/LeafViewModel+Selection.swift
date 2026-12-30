import SwiftUI
import PinkhaFFI

// ── Editing several blocks at once ────────────────────────────────────────────

/// Which blocks a tap in selection mode adds or removes. `blocks` is the
/// flattened tree: the children of a row are the deeper rows after it.
enum BlockSelection {
    /// A block goes in and out of the selection with its children, so what is
    /// checked is what an action touches. A child can still be taken out alone.
    static func toggling(_ id: String, in selection: Set<String>, blocks: [EditableBlock]) -> Set<String> {
        let subtree = subtree(of: id, in: blocks)
        return selection.contains(id) ? selection.subtracting(subtree) : selection.union(subtree)
    }

    /// Every block that moves when `id` is dragged: its children, or the whole
    /// selection when it is part of it.
    static func carried(by id: String, selection: Set<String>, blocks: [EditableBlock]) -> Set<String> {
        let roots = selection.contains(id) ? selection : [id]
        return roots.reduce(into: []) { $0.formUnion(subtree(of: $1, in: blocks)) }
    }

    /// The block and every block nested under it.
    static func subtree(of id: String, in blocks: [EditableBlock]) -> [String] {
        guard let index = blocks.firstIndex(where: { $0.id == id }) else { return [] }
        let depth = blocks[index].depth
        return [id] + blocks[(index + 1)...].prefix { $0.depth > depth }.map(\.id)
    }
}

public extension LeafViewModel {
    /// Applies one action to several blocks: one Rust call, one save, one
    /// undo step. `nil` when nothing was written.
    @discardableResult
    func editBlocks(_ ids: Set<String>, _ action: BlockSelectionActionFfi) -> BlockSelectionOutcomeFfi? {
        guard !ids.isEmpty else { return nil }
        return applyBlockEdit { try api.editBlocks(leafId: leafId, blockIds: Array(ids), action: action) }
    }

    /// Moves blocks, each with its children, before the row `target`, or to
    /// the end. Rust picks the level the place allows.
    @discardableResult
    func moveBlocks(_ ids: Set<String>, before target: String?) -> BlockSelectionOutcomeFfi? {
        applyBlockEdit { try api.moveBlocks(leafId: leafId, blockIds: Array(ids), beforeId: target) }
    }

    /// Pastes Markdown or a spreadsheet's rows as blocks at `id`. `false` when
    /// the text is only prose, which the text view pastes itself.
    func pasteBlocks(_ text: String, at id: String) -> Bool {
        var isProse = false
        let outcome = applyBlockEdit {
            guard let outcome = try api.pasteMarkdown(leafId: leafId, blockId: id, text: text) else {
                isProse = true
                throw CancellationError()
            }
            return outcome
        }
        if let last = outcome?.createdIds.last { autoFocusId = last }
        return !isProse
    }

    /// Pastes what `copyBlocks` took. `false` when this version cannot read it:
    /// the text beside it is pasted instead.
    func pasteCopiedBlocks(_ blocksJson: String, at id: String) -> Bool {
        var isReadable = true
        let outcome = applyBlockEdit {
            do {
                return try api.pasteCopiedBlocks(leafId: leafId, blockId: id, blocksJson: blocksJson)
            } catch PinkhaError.InvalidOperation {
                isReadable = false
                throw CancellationError()
            }
        }
        if let last = outcome?.createdIds.last { autoFocusId = last }
        return isReadable
    }

    /// Moves one row on screen only, where a drop put it, until `moveBlocks`
    /// saves the real move.
    func placeRow(_ id: String, before target: String?) {
        guard id != target, let source = blocks.firstIndex(where: { $0.id == id }) else { return }
        let row = blocks.remove(at: source)
        let destination = target.flatMap { target in blocks.firstIndex { $0.id == target } }
        blocks.insert(row, at: destination ?? blocks.count)
    }

    func deleteBlocks(ids: Set<String>) {
        editBlocks(ids, .delete)
    }

    /// iOS 26 `.onMove` handler.
    func moveBlock(from: IndexSet, to: Int) {
        moveBlocks(Set(from.map { blocks[$0].id }), before: blocks.indices.contains(to) ? blocks[to].id : nil)
    }

    private func restoreBlocks(_ blocksJson: String) {
        applyBlockEdit { try api.restoreBlocks(leafId: leafId, blocksJson: blocksJson) }
    }

    /// Runs an edit whose outcome replaces the blocks on screen, and
    /// registers its inverse.
    ///
    /// Rust edits what is saved, so typing still in flight is saved first. If
    /// that save fails, the edit does not run: its outcome would put the old
    /// text back over the typed one.
    @discardableResult
    private func applyBlockEdit(
        _ edit: () throws -> BlockSelectionOutcomeFfi
    ) -> BlockSelectionOutcomeFfi? {
        errorMessage = nil
        flushAllBursts()
        guard errorMessage == nil, conflict == nil else { return nil }
        do {
            let outcome = try edit()
            let tree = try JSONDecoder().decode([BlockFfi].self, from: Data(outcome.blocksJson.utf8))
            blocks = Self.flattenBlocks(tree, depth: 0)
            blockSnapshots = Dictionary(uniqueKeysWithValues: blocks.map { ($0.id, snapshotOf($0)) })
            if outcome.blocksJson != outcome.previousBlocksJson {
                undoMgr.registerUndo(withTarget: self) { vm in
                    vm.restoreBlocks(outcome.previousBlocksJson)
                }
            }
            return outcome
        } catch is CancellationError {
            return nil
        } catch {
            report(error)
            return nil
        }
    }
}
