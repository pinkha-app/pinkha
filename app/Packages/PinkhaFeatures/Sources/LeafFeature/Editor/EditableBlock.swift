import SwiftUI
import PinkhaFFI

// ── Editable model ────────────────────────────────────────────────────────────

/// In-memory representation of a block being edited. Captures the content,
/// spans and "done" state so the UI can update optimistically without waiting for SQLite.
public struct EditableBlock: Identifiable, Equatable, Sendable {
    public let id: String
    public var content: BlockContentFfi
    public var spans: [InlineTextFfi]
    public var done: Bool
    /// Block-level text color (matches Rust `Block.color`). When set, applies
    /// to every span that has no inline `.color(...)` override.
    public var color: String? = nil
    /// Block-level *background* color (Craft / Notion highlight).
    /// Painted as a soft tinted band behind the whole block content.
    /// Independent from `color`. Matches `Block.background_color`.
    public var backgroundColor: String? = nil
    /// Per-block writing direction (`"ltr"` / `"rtl"`). `nil` inherits
    /// the leaf-level direction. Matches `Block.text_direction`.
    public var textDirection: String? = nil
    /// For a numbered item, the number its list starts at. Matches
    /// `Block.list_start`.
    public var listStart: UInt32? = nil
    /// What is in a task's box beside empty and checked. Matches
    /// `Block.task_mark`.
    public var taskMark: String? = nil
    /// The character in a task's box, as in Markdown.
    var taskState: String { taskMark ?? (done ? "x" : " ") }
    /// Nesting depth (0 = top-level). The Rust domain models nesting as a
    /// recursive `Block.children` tree, but the editor UI renders a flat
    /// list — we flatten the tree at load time and use this depth to apply a
    /// left-padding so indented blocks appear indented. Indent/outdent then
    /// mutate the underlying tree on the Rust side; the next reload produces
    /// the same flat list with the updated depths.
    public var depth: Int = 0
    public var plainText: String { spans.map(\.content).joined() }
}

// ── Block types ────────────────────────────────────────────────────────────────

/// All block types the user can insert via the block picker.
public enum NewBlockType: String, CaseIterable, Identifiable {
    case text = "Text", title1 = "Title 1", title2 = "Title 2", title3 = "Title 3"
    case title4 = "Title 4", title5 = "Title 5", title6 = "Title 6"
    case quote = "Quote", callout = "Callout", titledCallout = "Titled callout", todo = "To do"
    case bulleted = "Bulleted list", numbered = "Numbered list"
    case code = "Code block"
    case formula = "Formula"
    case diagram = "Diagram"
    case comment = "Comment"
    case table = "Table"
    case footnote = "Footnote"
    case divider = "Divider"
    case leaf = "Leaf"
    case image = "Image"
    case pdf = "PDF"
    case video = "Video"
    case verse = "ONT Bible verse"
    public var id: String { rawValue }
    /// User-facing label resolved through `Localizable.xcstrings`.
    /// `rawValue` is a `String` which SwiftUI never localizes, so call
    /// sites must use this key — see [[localizedstringkey-trap]].
    public var displayName: LocalizedStringKey { LocalizedStringKey(displayKey) }
    /// Key of the label in `Localizable.xcstrings`.
    var displayKey: String {
        switch self {
        case .text:     return "Text"
        case .title1:   return "Title 1"
        case .title2:   return "Title 2"
        case .title3:   return "Title 3"
        case .title4:   return "Title 4"
        case .title5:   return "Title 5"
        case .title6:   return "Title 6"
        case .quote:    return "Quote"
        case .callout:  return "Callout"
        case .titledCallout: return "Titled callout"
        case .todo:     return "To do"
        case .bulleted: return "Bulleted list"
        case .numbered: return "Numbered list"
        case .code:     return "Code block"
        case .formula:  return "Formula"
        case .diagram:  return "Diagram"
        case .comment:  return "Comment"
        case .table:    return "Table"
        case .footnote: return "Footnote"
        case .divider:  return "Divider"
        case .leaf:     return "Leaf"
        case .image:    return "Image"
        case .pdf:      return "PDF"
        case .video:    return "Video"
        case .verse:    return "La Bible ONT"
        }
    }
    public var icone: String {
        switch self {
        case .text:     return "text.alignleft"
        case .title1:   return "1.circle.fill"
        case .title2:   return "2.circle"
        case .title3:   return "3.circle"
        case .title4:   return "4.circle"
        case .title5:   return "5.circle"
        case .title6:   return "6.circle"
        case .quote:    return "quote.bubble"
        case .callout:  return "lightbulb"
        case .titledCallout: return "exclamationmark.bubble"
        case .todo:     return "checkmark.square"
        case .bulleted: return "list.bullet"
        case .numbered: return "list.number"
        case .code:     return "chevron.left.forwardslash.chevron.right"
        case .formula:  return "function"
        case .diagram:  return "flowchart"
        case .comment:  return "eye.slash"
        case .table:    return "tablecells"
        case .footnote: return "textformat.superscript"
        case .divider:  return "minus"
        case .leaf:     return "doc.text"
        case .image:    return "photo"
        case .pdf:      return "doc.richtext"
        case .video:    return "video"
        case .verse:    return "book.closed"
        }
    }

    /// The type for Rust's `edit_blocks`; `nil` for a type that holds no
    /// text of its own, which would drop the text of the block it replaces.
    var blockKind: BlockKindFfi? {
        switch self {
        case .text:     return .text
        case .title1:   return .heading1
        case .title2:   return .heading2
        case .title3:   return .heading3
        case .title4:   return .heading4
        case .title5:   return .heading5
        case .title6:   return .heading6
        case .quote:    return .quote
        case .callout:  return .callout
        case .todo:     return .todo
        case .bulleted: return .bulleted
        case .numbered: return .numbered
        case .code:     return .code
        case .divider, .leaf, .image, .pdf, .video, .verse, .table, .footnote, .titledCallout, .formula, .diagram, .comment: return nil
        }
    }

    /// A block with nothing to show until something is picked for it.
    var comesFromAPicker: Bool {
        switch self {
        case .leaf, .image, .pdf, .video, .verse: return true
        default: return false
        }
    }

    /// What "Change to" offers, for one block or for a selection.
    public static var convertible: [NewBlockType] {
        allCases.filter { $0.blockKind != nil }
    }
}
