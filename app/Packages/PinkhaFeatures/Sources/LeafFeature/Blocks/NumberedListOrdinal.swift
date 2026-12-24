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

    /// The quotes and callouts a row is inside: every one draws its bar along
    /// the row.
    func enclosingBars(at index: Int) -> [ContainerBar] {
        guard indices.contains(index) else { return [] }
        var depth = self[index].depth
        var bars: [ContainerBar] = []
        for row in self[..<index].reversed() where row.depth < depth {
            depth = row.depth
            switch row.content {
            case .quote:                bars.append(ContainerBar(depth: depth, calloutKind: nil))
            case .callout(let kind, _, _): bars.append(ContainerBar(depth: depth, calloutKind: kind))
            default:                    break
            }
            if depth == 0 { break }
        }
        return bars.reversed()
    }

    /// The callouts whose blocks are hidden: those that open closed, but for
    /// what was tapped since.
    func foldedCallouts(tapped: [String: Bool] = [:]) -> Set<String> {
        Set(compactMap { block in
            guard case .callout(_, _, let fold) = block.content, fold != .fixed else { return nil }
            return (tapped[block.id] ?? (fold == .closed)) ? block.id : nil
        })
    }

    /// The rows inside a callout whose id is in `folded`.
    func rowsHidden(by folded: Set<String>) -> Set<String> {
        guard !folded.isEmpty else { return [] }
        var hidden: Set<String> = []
        var hiddenBelow: Int?
        for row in self {
            if let depth = hiddenBelow, row.depth > depth {
                hidden.insert(row.id)
                continue
            }
            hiddenBelow = folded.contains(row.id) ? row.depth : nil
        }
        return hidden
    }
}

/// The bar of a quote or of a callout, along what it holds.
struct ContainerBar: Hashable {
    let depth: Int
    /// `nil` for a quote.
    let calloutKind: String?
}
