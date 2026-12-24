import UIKit
import PinkhaFFI

/// What a leaf's list says of the place its reader is at, and how to put the
/// list back at such a place.
///
/// The list's rows are the leaf's head (cover, icon, title), one row per
/// block, then the row that adds one: the blocks are counted from the end, so
/// a head of two or three rows makes no difference.
@MainActor
struct ReadingPlaceRuler {
    let list: UICollectionView
    /// The blocks that have a row.
    private let blocks: [EditableBlock]
    /// Those and the ones a closed callout hides.
    private let all: [EditableBlock]

    init(list: UICollectionView, blocks: [EditableBlock], hidden: Set<String> = []) {
        self.list = list
        all = blocks
        self.blocks = hidden.isEmpty ? blocks : blocks.filter { !hidden.contains($0.id) }
    }

    private static let quoteLength = 48
    private static let neighbours = 4
    /// Closer than this is the same place: a third of a pixel.
    private static let exact: CGFloat = 0.34

    private var rowCount: Int { list.numberOfSections == 1 ? list.numberOfItems(inSection: 0) : 0 }
    private var firstBlockRow: Int { rowCount - 1 - blocks.count }
    var isLaidOut: Bool { rowCount > blocks.count && list.bounds.height > 0 }

    /// Where reading starts in the list's own view: under the bar. A covered
    /// leaf runs beneath it, so its own inset says nothing of the bar.
    var readingLine: CGFloat {
        max(list.adjustedContentInset.top, (list.window?.safeAreaInsets.top ?? 0) + Self.barHeight)
    }
    /// The navigation bar's own height.
    static let barHeight: CGFloat = 54

    private var topOffset: CGFloat { -list.adjustedContentInset.top }
    private var bottomOffset: CGFloat {
        max(topOffset, list.contentSize.height + list.adjustedContentInset.bottom - list.bounds.height)
    }
    private var lineInContent: CGFloat { list.contentOffset.y + readingLine }
    var isAtTop: Bool { list.contentOffset.y <= topOffset + 1 }

    // MARK: - Reading the place

    /// `nil` at the top of the leaf.
    func place() -> ReadingPlaceFfi? {
        guard isLaidOut, !isAtTop, !blocks.isEmpty else { return nil }
        let line = lineInContent
        guard let row = row(at: line) else { return nil }
        let index = row - firstBlockRow
        guard index >= 0 else {
            let head = max(1, frame(ofRow: firstBlockRow)?.minY ?? line)
            return ReadingPlaceFfi(block: nil, shift: Double((list.contentOffset.y - topOffset) / head))
        }
        let at = min(index, blocks.count - 1)
        let block = blocks[at]
        if let text = textView(ofRow: firstBlockRow + at), counts(text, in: block),
           let read = self.line(at: line, in: text) {
            return ReadingPlaceFfi(
                block: blockPlace(at, character: read.character, quote: read.quote), shift: Double(read.shift))
        }
        guard let frame = frame(ofRow: firstBlockRow + at), frame.height > 0 else { return nil }
        return ReadingPlaceFfi(
            block: blockPlace(at, character: nil, quote: ""), shift: Double((line - frame.minY) / frame.height))
    }

    private func blockPlace(_ index: Int, character: UInt32?, quote: String) -> BlockPlaceFfi {
        let after = blocks[(index + 1)...].prefix(Self.neighbours).map(\.id)
        let before = blocks[..<index].suffix(Self.neighbours).reversed().map(\.id)
        let nearby = (0..<Self.neighbours).flatMap { rank in
            [after, Array(before)].compactMap { $0.indices.contains(rank) ? $0[rank] : nil }
        }
        return BlockPlaceFfi(
            id: blocks[index].id, index: UInt32(all.firstIndex { $0.id == blocks[index].id } ?? index),
            character: character, quote: quote, nearby: nearby)
    }

    private func row(at y: CGFloat) -> Int? {
        let middle = CGPoint(x: list.bounds.midX, y: y)
        if let hit = list.indexPathForItem(at: middle) { return hit.item }
        return list.indexPathsForVisibleItems.map(\.item).min { a, b in
            distance(ofRow: a, to: y) < distance(ofRow: b, to: y)
        }
    }

    private func distance(ofRow row: Int, to y: CGFloat) -> CGFloat {
        guard let frame = frame(ofRow: row) else { return .infinity }
        return max(frame.minY - y, y - frame.maxY, 0)
    }

    private func frame(ofRow row: Int) -> CGRect? {
        guard row >= 0, row < rowCount else { return nil }
        return list.layoutAttributesForItem(at: IndexPath(item: row, section: 0))?.frame
    }

    // MARK: - Lines of text

    private func textView(ofRow row: Int) -> UITextView? {
        func first(in view: UIView) -> UITextView? {
            if let text = view as? UITextView { return text }
            for child in view.subviews { if let text = first(in: child) { return text } }
            return nil
        }
        return list.cellForItem(at: IndexPath(item: row, section: 0)).flatMap(first)
    }

    /// Rust counts characters in the block's own text. A row that shows
    /// something else — a verse, an embed — is measured by its height.
    private func counts(_ view: UITextView, in block: EditableBlock) -> Bool {
        !view.text.isEmpty && view.text == block.plainText
    }

    private func line(at y: CGFloat, in view: UITextView) -> (character: UInt32, quote: String, shift: CGFloat)? {
        let point = view.convert(CGPoint(x: 0, y: y), from: list)
        guard let hit = view.closestPosition(to: CGPoint(x: view.bounds.midX, y: point.y)) else { return nil }
        let start = view.tokenizer.position(from: hit, toBoundary: .line, inDirection: .storage(.backward)) ?? hit
        let caret = view.caretRect(for: start)
        guard caret.height > 0, caret.minY.isFinite else { return nil }
        let units = view.offset(from: view.beginningOfDocument, to: start)
        let text = view.text as NSString
        guard units <= text.length else { return nil }
        let before = text.substring(to: units)
        return (
            UInt32(before.unicodeScalars.count),
            String(text.substring(from: units).unicodeScalars.prefix(Self.quoteLength)),
            (point.y - caret.minY) / caret.height)
    }

    private func caret(at character: UInt32, in view: UITextView) -> CGRect? {
        let before = String(view.text.unicodeScalars.prefix(Int(character)))
        guard let position = view.position(from: view.beginningOfDocument, offset: before.utf16.count) else { return nil }
        let rect = view.caretRect(for: position)
        return rect.height > 0 && rect.minY.isFinite ? rect : nil
    }

    // MARK: - Going back to it

    /// Puts `place` back under the bar, at once. Rows get their real height
    /// only once laid out, so it goes there, measures, and corrects until
    /// nothing moves. Answers whether it settled.
    @discardableResult
    func go(to place: ResolvedPlaceFfi) -> Bool {
        guard isLaidOut else { return false }
        for _ in 0..<12 {
            guard let wanted = offset(of: place) else { return false }
            let reachable = min(max(wanted, topOffset), bottomOffset)
            if abs(reachable - list.contentOffset.y) < Self.exact { return true }
            list.setContentOffset(CGPoint(x: list.contentOffset.x, y: reachable), animated: false)
            list.layoutIfNeeded()
        }
        return false
    }

    /// Where the text starts in the list. A row takes its text's height a
    /// moment after the text has it, and holds it centred meanwhile: read
    /// then, the text would stand as many lines too high or too low as the
    /// row is short of.
    private func top(of text: UITextView, in cell: UICollectionViewCell, at row: CGRect) -> CGFloat {
        let inCell = text.convert(text.bounds, to: cell)
        let isAtRest = inCell.minY >= -0.5 && inCell.maxY <= cell.bounds.height + 0.5
            && abs(cell.bounds.height - row.height) < 0.5
        return row.minY + (isAtRest ? inCell.minY : 0)
    }

    private func offset(of place: ResolvedPlaceFfi) -> CGFloat? {
        guard let id = place.blockId else {
            guard let head = frame(ofRow: firstBlockRow)?.minY else { return nil }
            return topOffset + CGFloat(place.shift) * head
        }
        guard let index = blocks.firstIndex(where: { $0.id == id }) else {
            // Closed since: the callout that holds it.
            guard let rank = all.firstIndex(where: { $0.id == id }) else { return topOffset }
            let rows = Set(blocks.map(\.id))
            guard let holder = all[..<rank].last(where: { rows.contains($0.id) }) else { return topOffset }
            return offset(of: ResolvedPlaceFfi(blockId: holder.id, character: nil, shift: 0))
        }
        let row = firstBlockRow + index
        guard let frame = frame(ofRow: row) else { return nil }
        guard let cell = list.cellForItem(at: IndexPath(item: row, section: 0)) else {
            return frame.minY - readingLine
        }
        cell.layoutIfNeeded()
        if let character = place.character, let text = textView(ofRow: row), counts(text, in: blocks[index]),
           let caret = caret(at: character, in: text) {
            return top(of: text, in: cell, at: frame) + caret.minY + CGFloat(place.shift) * caret.height - readingLine
        }
        return frame.minY + CGFloat(place.shift) * frame.height - readingLine
    }
}
