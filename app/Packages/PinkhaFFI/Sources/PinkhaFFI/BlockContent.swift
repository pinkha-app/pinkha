import Foundation
import SwiftUI

// BlockContent — the big tagged enum.

public enum BlockContentFfi: Codable, Equatable, Sendable {
    case text([InlineTextFfi])
    case heading(level: Int, text: [InlineTextFfi])
    case quote(icon: String, text: [InlineTextFfi])
    /// A box with a type and a title; what it holds is nested in it. Mirrors
    /// Rust `BlockContent::Callout`.
    case callout(kind: String, title: [InlineTextFfi], fold: CalloutFoldFfi)
    case todo(done: Bool, text: [InlineTextFfi])
    case bulletedListItem([InlineTextFfi])
    case numberedListItem([InlineTextFfi])
    case code(language: String, text: String)
    case divider
    case breadcrumb
    case book(id: String)
    /// Reference to a child pinkha leaf. Mirrors Rust `BlockContent::Leaf`.
    case leaf(id: String)
    /// Rich URL bookmark / preview card. Mirrors Rust `BlockContent::Embed`.
    case embed(url: String)
    /// A picture kept next to the database. Mirrors Rust `BlockContent::Image`.
    /// `file` is the name in `ImageStorage.directory()`; the caption is
    /// edited like any block's text (`spansOrEmpty` / `withSpans`).
    case image(file: String, caption: [InlineTextFfi], width: ImageWidthFfi)
    /// A PDF kept with the pictures. Mirrors Rust `BlockContent::Pdf`.
    case pdf(PDFFfi)
    /// A video file, beside the pictures.
    case video(file: String, width: ImageWidthFfi)
    /// Verses of the ONT Bible. Mirrors Rust `BlockContent::Verse`.
    /// `reference` is the passage in the ONT site's form
    /// (`bereshit/bereshit-1?v=1-3`); `passage` is the text last fetched,
    /// refreshed by `refreshLeafVerses` when the corpus changes.
    case verse(reference: String, passage: VersePassageFfi?)
    /// The text of a footnote; its marks in the leaf name it by `label`.
    /// Mirrors Rust `BlockContent::Footnote`.
    case footnote(label: String, text: [InlineTextFfi])
    /// Mirrors Rust `BlockContent::Table`.
    case table(TableFfi)
    /// A formula on lines of its own, in TeX. Mirrors Rust
    /// `BlockContent::Math`.
    case math(tex: String)
    /// Lines only the editor shows (`%%…%%`). Mirrors Rust
    /// `BlockContent::Comment`.
    case comment(text: String)
    /// Markdown Pinkha does not interpret, read from a vault file. Mirrors Rust
    /// `BlockContent::Raw`. Shown read-only: its bytes go back to the file
    /// unchanged, so nothing in the editor may rewrite them.
    case raw(markdown: String)
    /// A variant this build does not know, kept as the JSON it arrived in.
    /// A leaf written by a newer core still opens, and saving it writes the
    /// variant back as it was instead of dropping it.
    case unknown(JSONValueFfi)

    private enum K: String, CodingKey {
        case Text, Heading, Quote, Todo, BulletedListItem, NumberedListItem, Code, Divider, Breadcrumb, Book, Leaf, Embed, Image, Pdf, Video, Verse, Table, Footnote, Callout, Math, Comment, Raw
    }
    private struct PayloadHeading: Codable { let level: Int; let text: [InlineTextFfi] }
    private struct PayloadQuote:   Codable { let icon: String?; let text: [InlineTextFfi] }
    private struct PayloadTodo:    Codable { let done: Bool; let text: [InlineTextFfi] }
    private struct PayloadCode:    Codable { let language: String; let text: String }
    private struct PayloadDb:      Codable { let id: String }
    private struct PayloadLeaf:    Codable { let id: String }
    private struct PayloadEmbed:   Codable { let url: String }
    private struct PayloadVideo:   Codable {
        let file: String
        let width: ImageWidthFfi.Step?
        let pixels: Int?
    }
    private struct PayloadImage:   Codable {
        let file: String
        let caption: [InlineTextFfi]?
        let width: ImageWidthFfi.Step?
        /// Only for a free width; absent, not null, otherwise.
        let pixels: Int?
    }
    private struct PayloadVerse:   Codable { let reference: String; let passage: VersePassageFfi? }
    private struct PayloadFootnote: Codable { let label: String; let text: [InlineTextFfi] }
    private struct PayloadCallout: Codable { let kind: String; let title: [InlineTextFfi]; let fold: CalloutFoldFfi? }
    private struct PayloadMath:    Codable { let tex: String }
    private struct PayloadComment: Codable { let text: String }
    private struct PayloadRaw:     Codable { let markdown: String }

    public init(from decoder: Decoder) throws {
        // Unit variants (Divider, Breadcrumb) are bare strings in serde's externally-tagged format.
        if let sv = try? decoder.singleValueContainer(), let s = try? sv.decode(String.self) {
            if s == "Divider"    { self = .divider;    return }
            if s == "Breadcrumb" { self = .breadcrumb; return }
        }
        // A unit variant this build does not know (a bare string) is kept
        // as it came; `.unknown` re-encodes it unchanged.
        guard let c = try? decoder.container(keyedBy: K.self) else {
            self = .unknown(try JSONValueFfi.unknownVariant(from: decoder, of: "BlockContent"))
            return
        }
        if let v = try? c.decode([InlineTextFfi].self, forKey: .Text)             { self = .text(v); return }
        if let v = try? c.decode(PayloadHeading.self,  forKey: .Heading)          { self = .heading(level: v.level, text: v.text); return }
        if let v = try? c.decode(PayloadQuote.self,    forKey: .Quote)            { self = .quote(icon: v.icon ?? "", text: v.text); return }
        if let v = try? c.decode(PayloadTodo.self,     forKey: .Todo)             { self = .todo(done: v.done, text: v.text); return }
        if let v = try? c.decode([InlineTextFfi].self, forKey: .BulletedListItem) { self = .bulletedListItem(v); return }
        if let v = try? c.decode([InlineTextFfi].self, forKey: .NumberedListItem) { self = .numberedListItem(v); return }
        if let v = try? c.decode(PayloadCode.self,     forKey: .Code)             { self = .code(language: v.language, text: v.text); return }
        if let v = try? c.decode(PayloadDb.self,       forKey: .Book)         { self = .book(id: v.id); return }
        if let v = try? c.decode(PayloadLeaf.self,     forKey: .Leaf)             { self = .leaf(id: v.id); return }
        if let v = try? c.decode(PayloadEmbed.self,    forKey: .Embed)            { self = .embed(url: v.url); return }
        if let v = try? c.decode(PayloadImage.self,    forKey: .Image)            {
            self = .image(file: v.file, caption: v.caption ?? [],
                          width: v.pixels.map(ImageWidthFfi.init(pixels:)) ?? ImageWidthFfi(step: v.width ?? .full))
            return
        }
        if let v = try? c.decode(PDFFfi.self,          forKey: .Pdf)              { self = .pdf(v); return }
        if let v = try? c.decode(PayloadVideo.self,    forKey: .Video)            {
            self = .video(file: v.file, width: v.pixels.map(ImageWidthFfi.init(pixels:)) ?? ImageWidthFfi(step: v.width ?? .full))
            return
        }
        if let v = try? c.decode(PayloadVerse.self,    forKey: .Verse)            { self = .verse(reference: v.reference, passage: v.passage); return }
        if let v = try? c.decode(TableFfi.self,        forKey: .Table)            { self = .table(v); return }
        if let v = try? c.decode(PayloadFootnote.self, forKey: .Footnote)         { self = .footnote(label: v.label, text: v.text); return }
        if let v = try? c.decode(PayloadCallout.self, forKey: .Callout) {
            self = .callout(kind: v.kind, title: v.title, fold: v.fold ?? .fixed); return
        }
        if let v = try? c.decode(PayloadMath.self,     forKey: .Math)             { self = .math(tex: v.tex); return }
        if let v = try? c.decode(PayloadComment.self,  forKey: .Comment)          { self = .comment(text: v.text); return }
        if let v = try? c.decode(PayloadRaw.self,      forKey: .Raw)              { self = .raw(markdown: v.markdown); return }
        // A newer variant, or a known one whose payload changed shape: keep
        // the JSON rather than make the whole leaf unreadable.
        self = .unknown(try JSONValueFfi.unknownVariant(from: decoder, of: "BlockContent"))
    }

    public func encode(to encoder: Encoder) throws {
        switch self {
        case .divider:
            var c = encoder.singleValueContainer(); try c.encode("Divider")
        case .breadcrumb:
            var c = encoder.singleValueContainer(); try c.encode("Breadcrumb")
        case .text(let v):
            var c = encoder.container(keyedBy: K.self); try c.encode(v, forKey: .Text)
        case .heading(let level, let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadHeading(level: level, text: text), forKey: .Heading)
        case .callout(let kind, let title, let fold):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadCallout(kind: kind, title: title, fold: fold), forKey: .Callout)
        case .quote(let icon, let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadQuote(icon: icon, text: text), forKey: .Quote)
        case .todo(let done, let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadTodo(done: done, text: text), forKey: .Todo)
        case .bulletedListItem(let v):
            var c = encoder.container(keyedBy: K.self); try c.encode(v, forKey: .BulletedListItem)
        case .numberedListItem(let v):
            var c = encoder.container(keyedBy: K.self); try c.encode(v, forKey: .NumberedListItem)
        case .code(let language, let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadCode(language: language, text: text), forKey: .Code)
        case .book(let id):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadDb(id: id), forKey: .Book)
        case .leaf(let id):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadLeaf(id: id), forKey: .Leaf)
        case .embed(let url):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadEmbed(url: url), forKey: .Embed)
        case .image(let file, let caption, let width):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadImage(file: file, caption: caption, width: width.nearestStep,
                                      pixels: width.freePixels), forKey: .Image)
        case .pdf(let pdf):
            var c = encoder.container(keyedBy: K.self); try c.encode(pdf, forKey: .Pdf)
        case .video(let file, let width):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadVideo(file: file, width: width.nearestStep, pixels: width.freePixels), forKey: .Video)
        case .verse(let reference, let passage):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadVerse(reference: reference, passage: passage), forKey: .Verse)
        case .table(let table):
            var c = encoder.container(keyedBy: K.self); try c.encode(table, forKey: .Table)
        case .footnote(let label, let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadFootnote(label: label, text: text), forKey: .Footnote)
        case .math(let tex):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadMath(tex: tex), forKey: .Math)
        case .comment(let text):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadComment(text: text), forKey: .Comment)
        case .raw(let markdown):
            var c = encoder.container(keyedBy: K.self)
            try c.encode(PayloadRaw(markdown: markdown), forKey: .Raw)
        case .unknown(let json):
            var c = encoder.singleValueContainer(); try c.encode(json)
        }
    }

    /// Concatenates the raw text of all inline spans, ignoring styles.
    public var plainText: String {
        switch self {
        case .text(let s):              return s.map(\.content).joined()
        case .heading(_, let s):        return s.map(\.content).joined()
        case .quote(_, let s):          return s.map(\.content).joined()
        case .callout(_, let s, _):     return s.map(\.content).joined()
        case .todo(_, let s):           return s.map(\.content).joined()
        case .bulletedListItem(let s):  return s.map(\.content).joined()
        case .numberedListItem(let s):  return s.map(\.content).joined()
        case .code(_, let t), .comment(let t): return t
        case .math(let tex):            return tex
        case .pdf(let pdf):             return pdf.title
        case .video(let file, _):       return videoTitle(file: file)
        case .image(_, let s, _):       return s.map(\.content).joined()
        case .footnote(_, let s):       return s.map(\.content).joined()
        case .table(let table):
            return table.rows.map { $0.map { $0.map(\.content).joined() }.joined(separator: "\t") }
                .joined(separator: "\n")
        // Searchable and copyable as the source it is.
        case .raw(let markdown):        return markdown
        default:                        return ""
        }
    }

    /// Returns the inline spans of the block, or an empty array for structural blocks (Divider, etc.).
    /// Code is one unstyled span, edited by the same text view as any block's text.
    public var spansOrEmpty: [InlineTextFfi] {
        switch self {
        case .text(let s):              return s
        case .heading(_, let s):        return s
        case .quote(_, let s):          return s
        case .callout(_, let s, _):     return s
        case .todo(_, let s):           return s
        case .bulletedListItem(let s):  return s
        case .numberedListItem(let s):  return s
        case .image(_, let s, _):       return s
        case .footnote(_, let s):       return s
        case .code(_, let text), .comment(let text):
            return text.isEmpty ? [] : [InlineTextFfi(content: text, styles: [])]
        default:                        return []
        }
    }

    /// Whether Rust's `edit_blocks` can give the block another type and keep
    /// all of its text. Only decides what the menu offers: Rust leaves any
    /// other block as it is.
    public var canChangeKind: Bool {
        switch self {
        case .text, .heading, .quote, .callout, .todo, .bulletedListItem, .numberedListItem, .code, .math, .comment:
            return true
        case .divider, .breadcrumb, .book, .leaf, .embed, .image, .pdf, .video, .verse, .table, .footnote, .raw, .unknown:
            return false
        }
    }

    /// `true` for content the editor must show but never rewrite: Markdown
    /// kept byte for byte, and variants this build does not know. Text edits
    /// are withheld from these blocks.
    public var isPreservedVerbatim: Bool {
        switch self {
        case .raw, .unknown: return true
        default:             return false
        }
    }

    /// `true` for a verse of the ONT Bible.
    public var isVerse: Bool { if case .verse = self { return true }; return false }
    /// `true` for an image block, whose spans are its caption.
    public var isImage: Bool { if case .image = self { return true }; return false }
    /// `true` for a code block, whose text takes no style and no shortcut.
    public var isCode: Bool { if case .code = self { return true }; return false }
    /// `true` for lines only the editor shows.
    public var isComment: Bool { if case .comment = self { return true }; return false }
    /// `true` for an item of a numbered list.
    public var isNumberedListItem: Bool { if case .numberedListItem = self { return true }; return false }
    /// `true` if this variant is a `.todo` block.
    public var isTodo: Bool { if case .todo = self { return true }; return false }
    /// `true` if this is a `.todo` block with `done == true`.
    public var isTodoDone: Bool { if case .todo(let d, _) = self { return d }; return false }
    /// `true` for a table, a formula or a diagram: wider than the page, it
    /// scrolls to be read, on a locked leaf too.
    public var scrollsSideways: Bool {
        switch self {
        case .table, .math: return true
        default:            return isDiagram
        }
    }

    /// Code in Mermaid. The rule of Rust's `domain::diagram`.
    public var isDiagram: Bool {
        guard case .code(let language, _) = self else { return false }
        return language.split(whereSeparator: \.isWhitespace).first?.lowercased() == "mermaid"
    }
    /// `true` for blocks that exist purely to be tapped — child-leaf
    /// references and embed cards. The editor keeps these interactive
    /// even on a locked leaf or in selection mode : disabling them
    /// would trap the user with no way to drill into a sub-leaf or
    /// open a referenced URL.
    public var isNavigationTarget: Bool {
        switch self {
        // A verse's link and glosses open on tap, locked or not.
        case .leaf, .embed, .verse, .pdf, .video: return true
        default:            return false
        }
    }

    /// Returns a copy of the block with its text replaced by a single unstyled span.
    public func withText(_ newText: String, done: Bool = false) -> BlockContentFfi {
        let spans = newText.isEmpty ? [] : [InlineTextFfi(content: newText, styles: [])]
        switch self {
        case .text:                     return .text(spans)
        case .heading(let l, _):        return .heading(level: l, text: spans)
        case .quote(let i, _):          return .quote(icon: i, text: spans)
        case .callout(let kind, _, let fold): return .callout(kind: kind, title: spans, fold: fold)
        case .todo(_, _):               return .todo(done: done, text: spans)
        case .bulletedListItem:         return .bulletedListItem(spans)
        case .numberedListItem:         return .numberedListItem(spans)
        case .image(let f, _, let w):   return .image(file: f, caption: spans, width: w)
        case .code(let language, _):    return .code(language: language, text: newText)
        case .comment:                  return .comment(text: newText)
        case .footnote(let label, _):   return .footnote(label: label, text: spans)
        default:                        return self
        }
    }

    /// Returns a copy of the block with its spans replaced by `spans`, preserving structure (level, icon, done).
    public func withSpans(_ spans: [InlineTextFfi], done: Bool = false) -> BlockContentFfi {
        switch self {
        case .text:                     return .text(spans)
        case .heading(let l, _):        return .heading(level: l, text: spans)
        case .quote(let i, _):          return .quote(icon: i, text: spans)
        case .callout(let kind, _, let fold): return .callout(kind: kind, title: spans, fold: fold)
        case .todo(_, _):               return .todo(done: done, text: spans)
        case .bulletedListItem:         return .bulletedListItem(spans)
        case .numberedListItem:         return .numberedListItem(spans)
        case .image(let f, _, let w):   return .image(file: f, caption: spans, width: w)
        case .footnote(let label, _):   return .footnote(label: label, text: spans)
        case .code(let language, _):
            return .code(language: language, text: spans.sourceText)
        case .comment:                  return .comment(text: spans.sourceText)
        default:                        return self
        }
    }
}

/// Mirrors the fields of Rust `BlockContent::Pdf`.
public struct PDFFfi: Codable, Equatable, Hashable, Sendable {
    /// The name in the pictures' folder.
    public let file: String
    /// The page shown first, from 1.
    public let page: Int?
    /// The most it may take on screen, in points.
    public let height: Int?

    public init(file: String, page: Int? = nil, height: Int? = nil) {
        self.file = file
        self.page = page
        self.height = height
    }

    public var title: String { pdfTitle(file: file) }
}

/// How wide an image block renders: one of three steps, or any width in
/// between. Mirrors Rust `ImageWidth`.
///
/// A free width is counted in the pixels Obsidian writes (`![[x|300]]`), on a
/// column of 720: it is a share of the column, whatever the screen.
public enum ImageWidthFfi: Equatable, Hashable, Sendable {
    case small, medium, full
    /// Built by `init(pixels:)`, so that a width which is a step is that step.
    case free(pixels: Int)

    public static let columnPixels = 720
    /// The three steps, narrowest first.
    public static let steps: [ImageWidthFfi] = [.small, .medium, .full]

    public init(pixels: Int) {
        switch pixels {
        case ...0:                 self = .small
        case Self.small.pixels:    self = .small
        case Self.medium.pixels:   self = .medium
        case Self.columnPixels...: self = .full
        default:                   self = .free(pixels: pixels)
        }
    }

    public var pixels: Int {
        switch self {
        case .small:            return Self.columnPixels / 3
        case .medium:           return Self.columnPixels * 2 / 3
        case .full:             return Self.columnPixels
        case .free(let pixels): return pixels
        }
    }

    /// Fraction of the text column the image takes.
    public var fraction: Double { Double(pixels) / Double(Self.columnPixels) }

    /// The widths stored by name; the raw values are serde's.
    enum Step: String, Codable {
        case small = "Small"
        case medium = "Medium"
        case full = "Full"
    }

    init(step: Step) {
        switch step {
        case .small:  self = .small
        case .medium: self = .medium
        case .full:   self = .full
        }
    }

    /// What a Pinkha from before free widths shows instead.
    var nearestStep: Step {
        switch pixels {
        case ...360: return .small
        case ...600: return .medium
        default:     return .full
        }
    }

    var freePixels: Int? {
        if case .free(let pixels) = self { return pixels }
        return nil
    }
}

/// Whether what a callout holds can be hidden, and how it opens. Mirrors Rust
/// `CalloutFold`.
public enum CalloutFoldFfi: String, Codable, Sendable, CaseIterable {
    case fixed = "Fixed", open = "Open", closed = "Closed"
}
