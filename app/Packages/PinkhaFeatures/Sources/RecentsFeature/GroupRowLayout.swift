import CoreGraphics

/// The row of group names at rest: where each name falls, and how wide the
/// capsule that shows them is. Numbers only.
struct GroupRowLayout {
    /// What shows of a neighbour: two or three letters.
    static let peek: CGFloat = 26
    static let restingFade: CGFloat = 14
    /// From the pill to the next name, at the tightest.
    private static let tightestClearance: CGFloat = 6

    /// The widths shown: a name too long is already cut short here.
    let nameWidths: [CGFloat]
    let selected: Int
    let margin: CGFloat
    let idealGap: CGFloat
    /// How far the pill reaches past the chosen name, on each side.
    let pillOverhang: CGFloat
    let maxWidth: CGFloat
    let minWidth: CGFloat
    /// Beyond it a name is cut short: its pill must hold in the capsule, with
    /// the edge of its neighbours on both sides.
    let longestName: CGFloat

    init(
        nameWidths: [CGFloat], selected: Int, margin: CGFloat, idealGap: CGFloat,
        pillOverhang: CGFloat, maxWidth: CGFloat, minWidth: CGFloat
    ) {
        let beside = nameWidths.count > 1
            ? Self.peek + pillOverhang + Self.tightestClearance : max(margin, pillOverhang)
        // Before the bar is first measured, nothing is cut.
        let longest = maxWidth > 0 ? max(0, maxWidth - 2 * beside) : .infinity
        self.longestName = longest
        self.nameWidths = nameWidths.map { min($0, longest) }
        self.selected = selected
        self.margin = margin
        self.idealGap = idealGap
        self.pillOverhang = pillOverhang
        self.maxWidth = maxWidth
        self.minWidth = minWidth
    }

    /// The same for the whole row, whichever group is chosen: nothing moves
    /// under the finger.
    var gap: CGFloat {
        guard maxWidth > 0, let longest = nameWidths.max() else { return idealGap }
        let room = (maxWidth - longest) / 2 - Self.peek
        return min(idealGap, max(room, pillOverhang + Self.tightestClearance))
    }

    var centers: [CGFloat] {
        var x = margin
        return nameWidths.map { width in
            defer { x += width + gap }
            return x + width / 2
        }
    }

    var rowWidth: CGFloat {
        margin * 2 + nameWidths.reduce(0, +) + gap * CGFloat(max(nameWidths.count - 1, 0))
    }

    /// The row from its start to the second group at least, or to the chosen
    /// one when it is further, then the start of the next.
    private var neededWidth: CGFloat {
        guard nameWidths.indices.contains(selected) else { return 0 }
        let last = max(selected, min(1, nameWidths.count - 1))
        let end = centers[last] + nameWidths[last] / 2
        return last == nameWidths.count - 1 ? end + margin : end + gap + Self.peek
    }

    var capsuleWidth: CGFloat { min(maxWidth, max(neededWidth, minWidth)) }

    /// On the first groups the row starts at the left edge; further, the
    /// group is in the middle, without a gap at the end of the row. A row
    /// shorter than its capsule sits in the middle of it.
    func restingOffset(in width: CGFloat) -> CGFloat {
        guard nameWidths.indices.contains(selected) else { return 0 }
        guard neededWidth > maxWidth else { return max(0, (width - rowWidth) / 2) }
        return min(max(width / 2 - centers[selected], min(0, width - rowWidth)), 0)
    }
}
