import PinkhaFFI
import PinkhaRichText

// ── Changing a block's type from what is typed in it ─────────────────────────

public extension LeafViewModel {

    /// Applies a markdown shortcut or an auto-embed.
    ///
    /// Two undo steps: the first gives back exactly what was typed (`- `), the
    /// next one removes the typing. The block's row is replaced by another
    /// kind of row, so focus is handed to the new one — without it the
    /// keyboard closes under the user's fingers.
    func convertWhileTyping(id: String, _ conversion: TypedConversion) {
        guard settleTyping(id: id, typed: conversion.typed) else { return }
        convertBlockContent(id: id, to: conversion.content)
        if case .embed = conversion.content { return }
        keyboardHandoverId = id
        focusAfterReplay(id: id)
        if case .divider = conversion.content {
            // A divider holds no caret: writing goes on below it.
            keyboardHandoverId = addBlock(type: .text, afterId: id)
        } else {
            // "The end" rather than its offset: a letter typed before the new
            // row has the focus still lands in the text, and the caret must
            // come after it.
            let length = conversion.content.spansOrEmpty.editorLength
            autoFocusOffset = conversion.caret < length ? conversion.caret : nil
            autoFocusId = id
        }
    }

    /// Applies an entry of the `/` menu. The block becomes `type` and keeps
    /// the text around the query. A type that holds no text (divider, image,
    /// verse) replaces only a block left empty; otherwise it goes below.
    ///
    /// Images and verses need their own sheet: for them this only takes the
    /// query out, and the leaf presents it.
    func applySlashCommand(_ type: NewBlockType, to id: String, pick: SlashPick) {
        let keepsText = pick.remaining.contains { !$0.content.isEmpty }
        switch type {
        case .leaf, .image, .pdf, .video, .verse:
            removeSlashQuery(from: id, pick: pick)
        case .footnote:
            guard settleTyping(id: id, typed: pick.typed) else { return }
            addFootnote(in: id, spans: pick.remaining, caret: pick.caret)
        case .divider where keepsText:
            removeSlashQuery(from: id, pick: pick)
            guard let dividerId = addBlock(type: .divider, afterId: id) else { return }
            keyboardHandoverId = addBlock(type: .text, afterId: dividerId)
        case .table where keepsText, .formula where keepsText, .diagram where keepsText:
            removeSlashQuery(from: id, pick: pick)
            keyboardHandoverId = addBlock(type: type, afterId: id)
        default:
            convertWhileTyping(id: id, TypedConversion(
                typed: pick.typed,
                content: blockContent(for: type, preserving: pick.remaining),
                caret: pick.caret))
        }
    }

    private func removeSlashQuery(from id: String, pick: SlashPick) {
        guard settleTyping(id: id, typed: pick.typed),
              let block = blocks.first(where: { $0.id == id }) else { return }
        applyBlockSnapshot(blockId: id, snapshot: BlockSnapshot(
            content: block.content, spans: pick.remaining, done: block.done))
    }

    /// Records `typed` as the block's text, as an undo step of its own.
    @discardableResult
    func settleTyping(id: String, typed: [InlineTextFfi]) -> Bool {
        guard let block = blocks.first(where: { $0.id == id }) else { return false }
        if block.spans != typed { saveBlock(id: id, spans: typed) }
        flushAllBursts()
        startNewUndoStep()
        return true
    }

    /// Closes the undo step of what was just typed.
    func endUndoStep() {
        flushAllBursts()
        startNewUndoStep()
    }

    /// Return on a line typed as `| a | b |`: it becomes the header of a
    /// table. Only from plain text: the line is read as Markdown.
    func startTableFromTypedHeader(id: String) -> Bool {
        guard let block = blocks.first(where: { $0.id == id }), case .text = block.content,
              block.spans.allSatisfy(\.styles.isEmpty),
              let table = try? TableFfi.started(by: block.plainText) else { return false }
        convertWhileTyping(id: id, TypedConversion(typed: block.spans, content: .table(table), caret: 0))
        return true
    }

    /// Return after `%%`: a comment starts, on lines of its own.
    func startCommentFromTypedMark(id: String) -> Bool {
        guard let block = blocks.first(where: { $0.id == id }), case .text = block.content,
              block.plainText == "%%" else { return false }
        convertWhileTyping(id: id, TypedConversion(typed: block.spans, content: .comment(text: ""), caret: 0))
        return true
    }

    /// Splits the undo group of the current run-loop turn. `UndoManager` puts
    /// everything registered in one turn in one group: without this, a single
    /// undo would remove the typed characters along with the conversion.
    ///
    /// The group is reopened at once: `UndoManager` opens one per turn on its
    /// own, not two, and closes it at the end of the turn. Either call missing
    /// its counterpart raises an Objective-C exception.
    internal func startNewUndoStep() {
        guard undoMgr.groupsByEvent, undoMgr.groupingLevel == 1 else { return }
        undoMgr.endUndoGrouping()
        undoMgr.beginUndoGrouping()
    }

    /// Undoing or redoing a conversion swaps the row again: keep the caret.
    private func focusAfterReplay(id: String) {
        undoMgr.registerUndo(withTarget: self) { vm in
            vm.autoFocusOffset = nil
            vm.autoFocusId = id
            vm.focusAfterReplay(id: id)
        }
    }
}
