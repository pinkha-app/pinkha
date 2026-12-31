import Foundation
import PinkhaFFI
import PinkhaRichText

// ── Footnotes ─────────────────────────────────────────────────────────────────

public extension LeafViewModel {

    /// Puts the mark of a new footnote in a block's text, at `caret` (UTF-16;
    /// `nil` is its end), and its note at the end of the leaf, where writing
    /// goes on. One undo step.
    func addFootnote(in id: String?, spans: [InlineTextFfi]? = nil, caret: Int? = nil) {
        flushAllBursts()
        guard let id = id ?? blocks.last(where: \.content.canHoldFootnoteMarks)?.id,
              let index = blocks.firstIndex(where: { $0.id == id }),
              blocks[index].content.canHoldFootnoteMarks else { return }
        do {
            let label = try api.freeFootnoteLabel(leafId: leafId)
            let text = spans ?? blocks[index].spans
            let mark = InlineTextFfi(content: label, styles: [.footnote(label)])
            applyBlockSnapshot(blockId: id, snapshot: BlockSnapshot(
                content: blocks[index].content, spans: text.inserting(mark, at: caret), done: blocks[index].done))
            keyboardHandoverId = try insertNote(label)
        } catch { report(error) }
    }

    /// A mark typed as `[^1]`: its note is added when the leaf has none.
    func addNoteIfMissing(for label: String) {
        guard note(for: label) == nil else { return }
        do { try insertNote(label, focused: false) } catch { report(error) }
    }

    /// The block of the note `label`, and the first block that marks it.
    func note(for label: String) -> EditableBlock? {
        blocks.first {
            if case .footnote(let name, _) = $0.content { return name.lowercased() == label.lowercased() }
            return false
        }
    }

    func firstMark(of label: String) -> EditableBlock? {
        blocks.first { block in
            var texts = [block.spans]
            if case .table(let table) = block.content { texts += table.rows.flatMap(\.self) }
            return texts.joined().contains { $0.footnoteLabel?.lowercased() == label.lowercased() }
        }
    }

    @discardableResult
    private func insertNote(_ label: String, focused: Bool = true) throws -> String {
        let id = try insertNewBlock(.footnote(label: label, text: []), afterId: nil)
        if focused {
            autoFocusOffset = 0
            autoFocusId = id
        }
        return id
    }
}

/// See `LeafView.requestedBlock`.
struct BlockRequest: Hashable {
    let id: String
    let count: Int
}

extension BlockContentFfi {
    /// Whether the block's own text can carry the mark of a footnote.
    var canHoldFootnoteMarks: Bool {
        switch self {
        case .text, .heading, .quote, .callout, .todo, .bulletedListItem, .numberedListItem, .image, .footnote: return true
        case .code, .comment, .divider, .breadcrumb, .book, .leaf, .embed, .pdf, .video, .verse, .table, .math, .raw, .unknown:      return false
        }
    }
}

extension Array where Element == InlineTextFfi {
    /// The text with `run` put at `offset` (UTF-16), or at its end.
    func inserting(_ run: InlineTextFfi, at offset: Int?) -> [InlineTextFfi] {
        guard let offset else { return self + [run] }
        var result: [InlineTextFfi] = []
        var start = 0
        var placed = false
        for span in self {
            let text = span.content as NSString
            if !placed, offset <= start + text.length {
                let cut = Swift.max(0, offset - start)
                let halves = [text.substring(to: cut), text.substring(from: cut)]
                if !halves[0].isEmpty { result.append(InlineTextFfi(content: halves[0], styles: span.styles)) }
                result.append(run)
                if !halves[1].isEmpty { result.append(InlineTextFfi(content: halves[1], styles: span.styles)) }
                placed = true
            } else {
                result.append(span)
            }
            start += text.length
        }
        return placed ? result : result + [run]
    }
}
