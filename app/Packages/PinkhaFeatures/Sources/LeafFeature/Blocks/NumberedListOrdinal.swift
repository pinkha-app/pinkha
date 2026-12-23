// ── Numbers of a numbered list ────────────────────────────────────────────────

extension Array where Element == EditableBlock {
    /// The number a numbered item shows: its place in its list, computed from
    /// the rows and never stored, so inserting, deleting, moving or undoing
    /// cannot leave a stale one. `nil` for any other block.
    ///
    /// A list is a run of numbered siblings. Blocks nested under an item belong
    /// to it and do not interrupt the run; any other sibling does, and the next
    /// item starts again at 1 — as in the vault file (`next_ordinal`) and on a
    /// published page (`<ol>`).
    func numberedListOrdinal(at index: Int) -> Int? {
        guard indices.contains(index), self[index].content.isNumberedListItem else { return nil }
        let depth = self[index].depth
        var ordinal = 1
        for row in self[..<index].reversed() {
            if row.depth > depth { continue }
            guard row.depth == depth, row.content.isNumberedListItem else { break }
            ordinal += 1
        }
        return ordinal
    }
}
