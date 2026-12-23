// ── Numbers of a numbered list ────────────────────────────────────────────────

extension Array where Element == EditableBlock {
    /// The number a numbered item shows: its place in its list, computed from
    /// the rows and never stored, so inserting, deleting, moving or undoing
    /// cannot leave a stale one. `nil` for any other block.
    ///
    /// A list is a run of numbered siblings. Blocks nested under an item belong
    /// to it and do not interrupt the run; any other sibling does, and the next
    /// item starts again at 1, unless it says where its list starts — as in the
    /// vault file (`list_numbers`) and on a published page (`<ol start>`).
    func numberedListOrdinal(at index: Int) -> Int? {
        guard indices.contains(index), self[index].content.isNumberedListItem else { return nil }
        let depth = self[index].depth
        if let start = self[index].listStart { return Int(start) }
        var ordinal = 1
        for row in self[..<index].reversed() {
            if row.depth > depth { continue }
            guard row.depth == depth, row.content.isNumberedListItem else { break }
            if let start = row.listStart { return Int(start) + ordinal }
            ordinal += 1
        }
        return ordinal
    }

    /// The quotes a row is inside, by the depth of each: every one draws its
    /// bar along the row.
    func enclosingQuoteDepths(at index: Int) -> [Int] {
        guard indices.contains(index) else { return [] }
        var depth = self[index].depth
        var quotes: [Int] = []
        for row in self[..<index].reversed() where row.depth < depth {
            depth = row.depth
            if case .quote = row.content { quotes.append(depth) }
            if depth == 0 { break }
        }
        return quotes.reversed()
    }
}
