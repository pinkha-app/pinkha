import PinkhaFFI

// ── Backspace at the start of a block ────────────────────────────────────────

/// What backspace at the very start of a non-empty text block does.
///
/// The rule: **no text may disappear.** A merge moves the block's spans into
/// the previous block and deletes this one, so it is only allowed when the
/// previous block can take those spans and this block has nothing beneath it
/// that the deletion would carry away. Otherwise the keystroke does not merge.
///
/// Before this rule, the spans were appended to whatever block came before —
/// a divider, a verse, an embed — whose content ignores spans, and the text
/// block was then deleted: the words were gone.
public enum BackspaceAtStart: Equatable {
    /// The first block's text joins the end of the leaf title.
    case mergeIntoTitle
    /// The text joins the end of the previous block, and this block goes.
    case mergeIntoPrevious(id: String)
    /// The previous block is a divider: it is removed, this block stays
    /// whole (what Notion does).
    case deletePreviousDivider(id: String)
    /// Nothing changes; the caret stays at the start of the block.
    case keep

    /// Decides for the row at `index` of the editor's flattened block list.
    public static func decide(blocks: [EditableBlock], at index: Int) -> BackspaceAtStart {
        guard blocks.indices.contains(index) else { return .keep }
        let block = blocks[index]
        // A caption belongs to its image: merging it up would delete the image.
        guard block.content.acceptsMergedText else { return .keep }

        let hasDescendants = blocks.indices.contains(index + 1)
            && blocks[index + 1].depth > block.depth

        guard index > 0 else {
            // Deleting this block would take its nested blocks with it.
            return hasDescendants ? .keep : .mergeIntoTitle
        }
        let previous = blocks[index - 1]

        if previous.content.acceptsMergedText {
            return hasDescendants ? .keep : .mergeIntoPrevious(id: previous.id)
        }
        if case .divider = previous.content {
            // Deleting the divider also deletes its subtree. When this block
            // is nested under it, this block would go too.
            return block.depth > previous.depth ? .keep : .deletePreviousDivider(id: previous.id)
        }
        return .keep
    }

    /// Whether the block that received the keystroke is gone afterwards.
    public var removesBlock: Bool {
        switch self {
        case .mergeIntoTitle, .mergeIntoPrevious: return true
        case .deletePreviousDivider, .keep:       return false
        }
    }
}

extension BlockContentFfi {
    /// Whether text merged into this block is kept: true only for blocks
    /// whose spans are their content. Exhaustive on purpose, so that a new
    /// variant has to decide.
    var acceptsMergedText: Bool {
        switch self {
        case .text, .heading, .quote, .callout, .todo, .bulletedListItem, .numberedListItem:
            return true
        // An image's spans are its caption: text merged in would silently
        // become one. In code it would lose its styles and become code.
        case .image, .code, .comment, .footnote:
            return false
        case .divider, .breadcrumb, .book, .leaf, .embed, .pdf, .video, .verse, .table, .math, .raw, .unknown:
            return false
        }
    }
}
