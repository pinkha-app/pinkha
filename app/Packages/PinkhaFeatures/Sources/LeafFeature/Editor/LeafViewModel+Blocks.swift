import SwiftUI
import PinkhaFFI
import PinkhaCore

// ── Block management ──────────────────────────────────────────────────────────

public extension LeafViewModel {

    /// Adds a block right below `afterId`, at the same level — or as its first
    /// child when it has some, since that is the line right below. Returns the
    /// new block's id.
    @discardableResult
    func addBlock(type: NewBlockType, initialSpans: [InlineTextFfi] = [], afterId: String? = nil, atStart: Bool = false) -> String? {
        do {
            let content: BlockContentFfi
            switch type {
            case .text:     content = .text([])
            case .title1:   content = .heading(level: 1, text: [])
            case .title2:   content = .heading(level: 2, text: [])
            case .title3:   content = .heading(level: 3, text: [])
            case .title4:   content = .heading(level: 4, text: [])
            case .title5:   content = .heading(level: 5, text: [])
            case .title6:   content = .heading(level: 6, text: [])
            case .quote:    content = .quote(icon: "", text: [])
            case .callout:  content = .quote(icon: "💡", text: [])
            case .titledCallout: content = .callout(kind: "note", title: [], fold: .fixed)
            case .todo:     content = .todo(done: false, text: [])
            case .bulleted: content = .bulletedListItem([])
            case .numbered: content = .numberedListItem([])
            case .code:     content = .code(language: "", text: "")
            case .formula:  content = .math(tex: "")
            case .diagram:  content = .code(language: "mermaid", text: firstDiagram)
            case .comment:  content = .comment(text: "")
            case .table:    content = .table(.blank())
            // A note comes with its mark: `addFootnote(in:)`.
            case .footnote: return nil
            case .divider:  content = .divider
            // `addNewChildLeaf(title:afterId:)`, `addLeafReference(to:afterId:)`.
            case .leaf:     return nil
            // Images come with a file: `addImage(_:afterId:)`.
            case .image:    return nil
            // Same: `addPDF(_:afterId:)`.
            case .pdf:      return nil
            case .video:    return nil
            // Verses come with a passage: `addVerse(_:afterId:)`.
            case .verse:    return nil
            }
            let newId = try insertNewBlock(
                content, spans: initialSpans.isEmpty ? content.spansOrEmpty : initialSpans, afterId: afterId, atStart: atStart)
            autoFocusOffset = 0
            autoFocusId = newId
            return newId
        } catch {
            report(error)
            return nil
        }
    }

    /// Saves a new block and shows it, in the same place in both. Its undo
    /// deletes it (and `deleteBlock` registers the redo).
    @discardableResult
    internal func insertNewBlock(_ content: BlockContentFfi, spans: [InlineTextFfi] = [],
                                 afterId: String?, atStart: Bool = false) throws -> String {
        let newId = UUID().uuidString.lowercased()
        let slot = insertionSlot(afterId: afterId, atStart: atStart)
        let newBlock = EditableBlock(id: newId, content: content, spans: spans, done: false,
                                     depth: slot.depth)
        let data = try JSONEncoder().encode(Self.blockTree(from: [newBlock]))
        try api.insertBlockTree(leafId: leafId, blockJson: String(decoding: data, as: UTF8.self),
                                parentId: slot.parentId, index: UInt32(slot.siblingIndex))
        blocks.insert(newBlock, at: slot.row)
        blockSnapshots[newId] = snapshotOf(newBlock)
        undoMgr.registerUndo(withTarget: self) { vm in vm.deleteBlock(id: newId) }
        return newId
    }

    /// Where a new block goes, in the rows and in the tree Rust keeps.
    private func insertionSlot(afterId: String?, atStart: Bool)
        -> (row: Int, depth: Int, parentId: String?, siblingIndex: Int) {
        if let afterId, let index = blocks.firstIndex(where: { $0.id == afterId }) {
            // Under the title of a callout, writing goes on inside it.
            if case .callout = blocks[index].content {
                if foldedCallouts.contains(afterId) { tappedFolds[afterId] = false }
                return (index + 1, blocks[index].depth + 1, afterId, 0)
            }
            if descendantRunLength(at: index) > 0 {
                return (index + 1, blocks[index].depth + 1, afterId, 0)
            }
            return (index + 1, blocks[index].depth, parentId(of: index), siblingIndex(of: index) + 1)
        }
        let roots = blocks.filter { $0.depth == 0 }.count
        return atStart ? (0, 0, nil, 0) : (blocks.count, 0, nil, roots)
    }

    /// The number `block` shows when it is a numbered item.
    internal func numberedListOrdinal(of block: EditableBlock) -> Int? {
        guard block.content.isNumberedListItem,
              let index = blocks.firstIndex(where: { $0.id == block.id }) else { return nil }
        return blocks.numberedListOrdinal(at: index)
    }

    internal func enclosingBars(of block: EditableBlock) -> [ContainerBar] {
        guard block.depth > 0, let index = blocks.firstIndex(where: { $0.id == block.id }) else { return [] }
        return blocks.enclosingBars(at: index)
    }

    /// See `foldedCallouts(tapped:)`. Reading is not writing: a tap changes nothing in
    /// the leaf, and works on a locked one.
    internal var foldedCallouts: Set<String> {
        blocks.foldedCallouts(tapped: tappedFolds)
    }

    internal func toggleFold(id: String) {
        tappedFolds[id] = !foldedCallouts.contains(id)
    }

    /// Saves a picked image and inserts an image block for it after
    /// `afterId` (or at the end). Off the main thread, `VaultImageEncoder`
    /// re-encodes what Obsidian cannot show (HEIC → JPEG) and removes any
    /// location; a picture without one keeps its bytes. Undo removes the
    /// block; the file stays, so redo can bring it back.
    func addImage(_ picked: PickedImage, afterId: String?) async {
        do {
            let file = try await Task.detached(priority: .userInitiated) {
                let prepared = try VaultImageEncoder.prepare(picked.data, fileExtension: picked.fileExtension)
                return try ImageStorage.save(prepared.data, fileExtension: prepared.fileExtension)
            }.value
            activeBlockId = try insertNewBlock(.image(file: file, caption: [], width: .full), afterId: afterId)
        } catch { report(error) }
    }

    func addPDF(_ source: URL, afterId: String?) async {
        do {
            let file = try await Task.detached(priority: .userInitiated) {
                let scoped = source.startAccessingSecurityScopedResource()
                defer { if scoped { source.stopAccessingSecurityScopedResource() } }
                return try ImageStorage.savePDF(from: source)
            }.value
            activeBlockId = try insertNewBlock(.pdf(PDFFfi(file: file)), afterId: afterId)
        } catch { report(error) }
    }

    func addVideo(_ source: URL, afterId: String?) async {
        do {
            let file = try await VideoStorage.save(from: source)
            activeBlockId = try insertNewBlock(.video(file: file, width: .full), afterId: afterId)
        } catch { report(error) }
    }

    /// Inserts a `Page` block at the end of the leaf — used when a
    /// child leaf has been created from the bubble while this doc was on
    /// screen. Going through this method (instead of a direct FFI call)
    /// keeps `blocks`, `blockSnapshots` and the undo stack in sync, so
    /// the next burst flush doesn't overwrite the new block.
    func addChildLeafBlock(childLeafId: String) {
        do {
            let content = BlockContentFfi.leaf(id: childLeafId)
            let data    = try JSONEncoder().encode(content)
            let newId   = try api.addBlock(leafId: leafId,
                                           blockContentJson: String(decoding: data, as: UTF8.self))
            let newBlock = EditableBlock(id: newId, content: content, spans: [], done: false)
            blocks.append(newBlock)
            blockSnapshots[newId] = snapshotOf(newBlock)
            undoMgr.registerUndo(withTarget: self) { vm in vm.deleteBlock(id: newId) }
        } catch { report(error) }
    }

    /// A new leaf nested in this one, and the block that leads to it.
    func addNewChildLeaf(title: String, afterId: String?) -> Bool {
        do {
            let child = try api.createLeaf(title: title)
            try api.updateLeafParent(leafId: child, newParentLeafId: leafId)
            activeBlockId = try insertNewBlock(.leaf(id: child), afterId: afterId)
            return true
        } catch {
            report(error)
            return false
        }
    }

    /// A block that leads to a leaf, which stays where it is filed.
    func addLeafReference(to id: String, afterId: String?) {
        do { activeBlockId = try insertNewBlock(.leaf(id: id), afterId: afterId) } catch { report(error) }
    }

    /// Number of rows immediately after `index` that are descendants of the
    /// block at `index` — the contiguous run with a strictly greater depth.
    ///
    /// `blocks` is a *flattened* depth-first view of a tree Rust still owns
    /// as a real hierarchy, so a parent and its children are sibling rows
    /// here. Anything that removes a parent has to remove that run too.
    private func descendantRunLength(at index: Int) -> Int {
        let depth = blocks[index].depth
        var length = 0
        var cursor = index + 1
        while cursor < blocks.count, blocks[cursor].depth > depth {
            length += 1
            cursor += 1
        }
        return length
    }

    /// Rebuilds the real block tree from a contiguous run of flattened rows.
    ///
    /// `run[0]` is the subtree root and everything after it is a descendant,
    /// ordered depth-first — which is exactly how `flattenBlocks` produced
    /// them. Regrouping by depth reverses that flattening losslessly.
    private static func blockTree(from run: [EditableBlock]) -> BlockFfi {
        let root = run[0]
        var children: [BlockFfi] = []
        var cursor = 1
        while cursor < run.count {
            let childDepth = run[cursor].depth
            var end = cursor + 1
            while end < run.count, run[end].depth > childDepth { end += 1 }
            children.append(blockTree(from: Array(run[cursor..<end])))
            cursor = end
        }
        return BlockFfi(
            id: root.id,
            content: root.content.withSpans(root.spans, done: root.done),
            children: children,
            color: root.color,
            backgroundColor: root.backgroundColor,
            textDirection: root.textDirection,
            listStart: root.listStart,
            taskMark: root.taskMark
        )
    }

    /// Id of the block that owns the row at `index`, or `nil` at top level.
    /// The parent is the nearest preceding row one depth shallower.
    private func parentId(of index: Int) -> String? {
        let depth = blocks[index].depth
        guard depth > 0 else { return nil }
        var cursor = index - 1
        while cursor >= 0 {
            if blocks[cursor].depth == depth - 1 { return blocks[cursor].id }
            cursor -= 1
        }
        return nil
    }

    /// Position of the row at `index` among its siblings.
    private func siblingIndex(of index: Int) -> Int {
        let depth = blocks[index].depth
        var position = 0
        var cursor = index - 1
        while cursor >= 0 {
            let d = blocks[cursor].depth
            if d < depth { break }      // reached the parent
            if d == depth { position += 1 }
            cursor -= 1
        }
        return position
    }

    func deleteBlock(id: String) {
        flushBurst(blockId: id)
        guard let index = blocks.firstIndex(where: { $0.id == id }) else { return }
        // Capture the tree position *before* deleting — afterwards the rows
        // are gone and the parent/sibling relationship can't be recovered.
        let parent = parentId(of: index)
        let sibling = siblingIndex(of: index)
        do {
            try api.deleteBlock(leafId: leafId, blockId: id)
            // Rust's `delete_from_tree` drops the block *and its whole
            // subtree*. Removing only this row would leave the children
            // rendered as orphans pointing at a block that no longer
            // exists — and typing into one would fail with `NotFound` and
            // silently discard the keystrokes.
            let runEnd = index + descendantRunLength(at: index)
            let removed = Array(blocks[index...runEnd])
            blocks.removeSubrange(index...runEnd)
            for block in removed { blockSnapshots.removeValue(forKey: block.id) }
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.restoreBlockRun(removed, at: index, parentId: parent, siblingIndex: sibling)
            }
        } catch { report(error) }
    }

    /// Backspace at the very start of the non-empty text block `id`, whose
    /// text is `spans`. Applies `BackspaceAtStart.decide` and returns what it
    /// did, so the view can move focus (the title, for `.mergeIntoTitle`).
    ///
    /// Each outcome is a single undo step that puts back exactly what was
    /// there: the previous block's text, this block, or the divider.
    @discardableResult
    func backspaceAtStart(of id: String, spans: [InlineTextFfi]) -> BackspaceAtStart {
        flushAllBursts()
        guard let index = blocks.firstIndex(where: { $0.id == id }) else { return .keep }
        // The text view is the source of truth for what the block holds now.
        blocks[index].spans = spans
        let action = BackspaceAtStart.decide(blocks: blocks, at: index)
        switch action {
        case .keep:
            break

        case .mergeIntoTitle:
            undoMgr.beginUndoGrouping()
            title += spans.sourceText
            saveTitle()
            deleteBlock(id: id)
            undoMgr.endUndoGrouping()

        case .mergeIntoPrevious(let previousId):
            guard let previousIndex = blocks.firstIndex(where: { $0.id == previousId }) else { return .keep }
            let before = snapshotOf(blocks[previousIndex])
            let mergeOffset = blocks[previousIndex].spans.editorLength
            undoMgr.beginUndoGrouping()
            blocks[previousIndex].spans += spans
            persistBlockRaw(blocks[previousIndex])
            blockSnapshots[previousId] = snapshotOf(blocks[previousIndex])
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.applyBlockSnapshot(blockId: previousId, snapshot: before)
            }
            deleteBlock(id: id)
            undoMgr.endUndoGrouping()
            autoFocusOffset = mergeOffset
            autoFocusId = previousId

        case .deletePreviousDivider(let dividerId):
            deleteBlock(id: dividerId)
            autoFocusOffset = 0
            autoFocusId = id
        }
        return action
    }

    /// Undo of a delete: puts the whole subtree back where it was, with its
    /// ids, nesting and attributes intact, and registers the redo.
    ///
    /// Goes through `insert_block_tree` rather than `add_block` — the latter
    /// appends a bare `BlockContent` at the document root, so it could not
    /// express nesting, colour, background colour or writing direction, and
    /// undoing the deletion of a styled indented block used to bring it back
    /// flat and unstyled *and persist that*.
    private func restoreBlockRun(
        _ run: [EditableBlock],
        at index: Int,
        parentId parent: String?,
        siblingIndex sibling: Int
    ) {
        guard !run.isEmpty else { return }
        do {
            let tree = Self.blockTree(from: run)
            let data = try JSONEncoder().encode(tree)
            try api.insertBlockTree(
                leafId: leafId,
                blockJson: String(decoding: data, as: UTF8.self),
                parentId: parent,
                index: UInt32(sibling)
            )
            let at = min(index, blocks.count)
            blocks.insert(contentsOf: run, at: at)
            for block in run { blockSnapshots[block.id] = snapshotOf(block) }
            autoFocusOffset = nil
            autoFocusId = run[0].id
            // Redo: delete it again.
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.deleteBlock(id: run[0].id)
            }
        } catch { report(error) }
    }

    /// Toggles the "done" state of a todo block. Undo toggles it back (auto-re-registration).
    func toggleBlockDone(id: String) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        setTaskState(id: id, blocks[idx].done ? " " : "x")
    }

    /// Puts a character in a task's box: `/` in progress, `-` cancelled…
    func setTaskState(id: String, _ state: String) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }), blocks[idx].taskState != state else { return }
        flushBurst(blockId: id)
        let previous = blocks[idx].taskState
        do {
            try api.setTaskState(leafId: leafId, blockId: id, state: state)
        } catch {
            report(error)
            return
        }
        blocks[idx].done = TaskState.isOver(state)
        blocks[idx].taskMark = [" ", "x"].contains(state) ? nil : state
        blockSnapshots[id] = snapshotOf(blocks[idx])
        undoMgr.registerUndo(withTarget: self) { vm in vm.setTaskState(id: id, previous) }
    }

    /// Updates the emoji icon of a callout block. Undo restores the previous icon.
    func updateBlockIcon(id: String, icon: String) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        guard case .quote(let oldIcon, _) = blocks[idx].content, oldIcon != icon else { return }
        blocks[idx].content = .quote(icon: icon, text: blocks[idx].spans)
        persistBlock(blocks[idx])
        undoMgr.registerUndo(withTarget: self) { vm in
            vm.updateBlockIcon(id: id, icon: oldIcon)
        }
    }

    /// Converts a block's content (markdown shortcut: text → heading, etc.).
    /// Undo restores the previous content + spans; redo re-applies the conversion.
    func convertBlockContent(id: String, to newContent: BlockContentFfi) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        let oldContent = blocks[idx].content
        let oldSpans = blocks[idx].spans
        let oldDone = blocks[idx].done
        let oldMark = blocks[idx].taskMark
        blocks[idx].content = newContent
        // Carry over the spans embedded in `newContent` so a "Change
        // to" conversion from the context menu keeps the user's text.
        // Markdown shortcuts pass spans=[] here too (the coordinator
        // builds the new content with the stripped text), so this
        // matches both call sites.
        blocks[idx].spans = newContent.spansOrEmpty
        blocks[idx].done = false
        blocks[idx].taskMark = nil
        persistBlock(blocks[idx])
        undoMgr.registerUndo(withTarget: self) { vm in
            guard let i = vm.blocks.firstIndex(where: { $0.id == id }) else { return }
            vm.blocks[i].content = oldContent
            vm.blocks[i].spans = oldSpans
            vm.blocks[i].done = oldDone
            vm.persistBlock(vm.blocks[i])
            if let oldMark {
                do {
                    try vm.api.setTaskState(leafId: vm.leafId, blockId: id, state: oldMark)
                    vm.blocks[i].taskMark = oldMark
                } catch { vm.report(error) }
            }
            vm.undoMgr.registerUndo(withTarget: vm) { vm in
                vm.convertBlockContent(id: id, to: newContent)
            }
        }
    }

    func startNavigationRepeat(from: String, next: Bool) {
        guard !repeater.active else { return }
        focusedBlockId = from
        repeater.start { [weak self] in self?.navigationStep(next: next) }
    }

    func stopNavigationRepeat() {
        repeater.stop()
        focusedBlockId = nil
    }

    private func navigationStep(next: Bool) {
        guard let cid = focusedBlockId,
              let idx = blocks.firstIndex(where: { $0.id == cid }) else { stopNavigationRepeat(); return }
        if next {
            guard idx < blocks.count - 1 else { stopNavigationRepeat(); return }
            let nid = blocks[idx + 1].id
            autoFocusOffset = 0; focusedBlockId = nid; autoFocusId = nid
        } else {
            guard idx > 0 else { stopNavigationRepeat(); return }
            let nid = blocks[idx - 1].id
            autoFocusOffset = nil; focusedBlockId = nid; autoFocusId = nid
        }
    }

    /// Puts the block under the one before it at the same level. A block that
    /// opens its level has nothing to go under and stays where it is.
    func indentBlock(id: String) { editBlocks([id], .indent) }

    /// Lifts the block to its parent's level, right after it.
    func outdentBlock(id: String) { editBlocks([id], .outdent) }

    /// Applies (or clears with `nil`) the per-block writing direction.
    /// Mutates the in-memory `EditableBlock` so the editor re-orients
    /// immediately, then persists via the FFI. Registers the inverse
    /// on the UndoManager.
    func setBlockTextDirection(id: String, direction: String?) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        let previous = blocks[idx].textDirection
        guard previous != direction else { return }
        blocks[idx].textDirection = direction
        do {
            try api.setBlockTextDirection(leafId: leafId, blockId: id, textDirection: direction)
        } catch {
            report(error)
            return
        }
        undoMgr.registerUndo(withTarget: self) { vm in
            vm.setBlockTextDirection(id: id, direction: previous)
        }
    }

    /// Starts a list at `start` with this numbered item, or goes on with the
    /// list before it (`nil`).
    func setListStart(id: String, _ start: UInt32?) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }), blocks[idx].listStart != start else { return }
        flushBurst(blockId: id)
        let previous = blocks[idx].listStart
        do {
            try api.setListStart(leafId: leafId, blockId: id, start: start)
        } catch {
            report(error)
            return
        }
        blocks[idx].listStart = start
        undoMgr.registerUndo(withTarget: self) { vm in vm.setListStart(id: id, previous) }
    }

    /// Applies (or clears with `nil`) the block-level *background* color
    /// (Craft / Notion highlight). Mutates the in-memory `EditableBlock`
    /// so the soft tinted band repaints immediately, then persists via
    /// the FFI. Registers the inverse on the UndoManager.
    func setBlockBackgroundColor(id: String, color: String?) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        let previous = blocks[idx].backgroundColor
        guard previous != color else { return }
        blocks[idx].backgroundColor = color
        do {
            try api.setBlockBackgroundColor(leafId: leafId, blockId: id, backgroundColor: color)
        } catch {
            report(error)
            return
        }
        undoMgr.registerUndo(withTarget: self) { vm in
            vm.setBlockBackgroundColor(id: id, color: previous)
        }
    }

    /// Applies (or clears with `nil`) the block-level text colour. Mutates
    /// the in-memory `EditableBlock` so the re-render picks up the new
    /// default foreground immediately, then persists via the FFI. Registers
    /// the inverse on the UndoManager so cmd-Z restores the previous colour.
    func setBlockColor(id: String, color: String?) {
        guard let idx = blocks.firstIndex(where: { $0.id == id }) else { return }
        let previous = blocks[idx].color
        guard previous != color else { return }
        blocks[idx].color = color
        do {
            try api.setBlockColor(leafId: leafId, blockId: id, color: color)
        } catch {
            report(error)
            return
        }
        undoMgr.registerUndo(withTarget: self) { vm in
            vm.setBlockColor(id: id, color: previous)
        }
    }

    /// Duplicates a block (with its descendants, all freshly UUID'd)
    /// and inserts the clone right after the original at the same
    /// tree level. Reloads via DFS-flatten so the visible list
    /// mirrors the Rust tree, then focuses the new block so the user
    /// sees where the copy landed. The undo inverse is a plain delete
    /// — the clone has a known UUID, no need to compare snapshots.
    func duplicateBlock(id: String) {
        flushAllBursts()
        do {
            let newId = try api.duplicateBlock(leafId: leafId, blockId: id)
            reloadBlocksAfterStructuralChange()
            autoFocusId = newId
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.deleteBlock(id: newId)
            }
        } catch {
            report(error)
        }
    }

    /// Reloads the full leaf from SQLite after a structural mutation
    /// (duplicate). Index-based bookkeeping is no longer enough once
    /// the tree changes shape — we use the same DFS-flatten as `load()` so
    /// the visible block list mirrors the Rust tree, with `depth` driving
    /// the visual indentation in the row view.
    private func reloadBlocksAfterStructuralChange() {
        guard let doc = try? api.getLeaf(id: leafId) else { return }
        blocks = LeafViewModel.flattenBlocks(doc.blocks, depth: 0)
    }
}
