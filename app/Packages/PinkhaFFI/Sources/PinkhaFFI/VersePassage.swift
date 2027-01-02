import Foundation

// Mirrors of Rust `domain::verse` — the text of an ONT Bible passage as a
// verse block keeps it. Pinkha's own model, not the ONT wire format: Rust
// reads the corpus and flattens it into these runs.

/// The text of a passage as last fetched. Mirrors Rust `VersePassage`.
public struct VersePassageFfi: Codable, Equatable, Sendable {
    public let bookTitle: String
    public let bookFrench: String?
    public let unitNumber: Int
    public let verses: [PassageVerseFfi]
    /// The book file's fingerprint when this text was taken.
    public let fingerprint: String

    enum CodingKeys: String, CodingKey {
        case bookTitle = "book_title", bookFrench = "book_french", unitNumber = "unit_number"
        case verses, fingerprint
    }

    public init(bookTitle: String, bookFrench: String?, unitNumber: Int,
                verses: [PassageVerseFfi], fingerprint: String) {
        self.bookTitle = bookTitle; self.bookFrench = bookFrench
        self.unitNumber = unitNumber; self.verses = verses; self.fingerprint = fingerprint
    }

    /// `Bereshit 1:1-3, 7`, the label the ONT site gives the same passage.
    /// Same rule as Rust `VersePassage::label`.
    public var label: String {
        let unit = "\(bookTitle) \(unitNumber)"
        return verses.isEmpty ? unit : "\(unit):\(Self.ranges(of: verses.map(\.n)))"
    }

    /// `1-3, 7`: verse numbers, the ones in a row written by their ends.
    public static func ranges(of numbers: some Sequence<Int>, separator: String = ", ") -> String {
        numbers.sorted().reduce(into: [ClosedRange<Int>]()) { ranges, n in
            if let range = ranges.last, range.upperBound + 1 == n {
                ranges[ranges.count - 1] = range.lowerBound...n
            } else {
                ranges.append(n...n)
            }
        }
        .map { $0.count == 1 ? "\($0.lowerBound)" : "\($0.lowerBound)-\($0.upperBound)" }
        .joined(separator: separator)
    }
}

/// One verse. Mirrors Rust `PassageVerse`.
public struct PassageVerseFfi: Codable, Equatable, Sendable {
    public let n: Int
    public let runs: [PassageRunFfi]

    public init(n: Int, runs: [PassageRunFfi]) { self.n = n; self.runs = runs }
}

/// What a piece of verse text designates. Mirrors Rust `RunTone`.
public enum RunToneFfi: String, Codable, Sendable {
    case plain = "Plain"
    /// A word the ONT leaves untranslated (`ʾElohim`).
    case term = "Term"
    /// A name (`ʿEden`).
    case name = "Name"
    /// A reference to another passage.
    case crossReference = "CrossReference"

    /// A tone a later version of Pinkha may add reads as plain text.
    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = RunToneFfi(rawValue: raw) ?? .plain
    }
}

/// A piece of verse text. Mirrors Rust `PassageRun` (`#[serde(tag = "kind")]`).
public indirect enum PassageRunFfi: Codable, Equatable, Sendable {
    case text(String, italic: Bool, strong: Bool, tone: RunToneFfi)
    /// Hebrew, after its transliteration when there is one.
    case hebrew(transliteration: String?, hebrew: String)
    /// The translator's note on the word before it — opened on tap.
    case gloss([PassageRunFfi])
    case lineBreak

    private enum K: String, CodingKey {
        case kind, text, italic, strong, tone, transliteration, hebrew, runs
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: K.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "Hebrew":
            self = .hebrew(transliteration: try c.decodeIfPresent(String.self, forKey: .transliteration),
                           hebrew: try c.decode(String.self, forKey: .hebrew))
        case "Gloss":
            self = .gloss(try c.decode([PassageRunFfi].self, forKey: .runs))
        case "LineBreak":
            self = .lineBreak
        default:
            // "Text", and any kind a later version adds: keep its words.
            self = .text(try c.decodeIfPresent(String.self, forKey: .text) ?? "",
                         italic: try c.decodeIfPresent(Bool.self, forKey: .italic) ?? false,
                         strong: try c.decodeIfPresent(Bool.self, forKey: .strong) ?? false,
                         tone: try c.decodeIfPresent(RunToneFfi.self, forKey: .tone) ?? .plain)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: K.self)
        switch self {
        case .text(let text, let italic, let strong, let tone):
            try c.encode("Text", forKey: .kind)
            try c.encode(text, forKey: .text)
            try c.encode(italic, forKey: .italic)
            try c.encode(strong, forKey: .strong)
            try c.encode(tone, forKey: .tone)
        case .hebrew(let transliteration, let hebrew):
            try c.encode("Hebrew", forKey: .kind)
            try c.encodeIfPresent(transliteration, forKey: .transliteration)
            try c.encode(hebrew, forKey: .hebrew)
        case .gloss(let runs):
            try c.encode("Gloss", forKey: .kind)
            try c.encode(runs, forKey: .runs)
        case .lineBreak:
            try c.encode("LineBreak", forKey: .kind)
        }
    }
}

/// A book the verse picker offers. Decoded from `ontVerseCatalog`.
public struct VerseCatalogBookFfi: Codable, Equatable, Identifiable, Sendable {
    public let id: String
    public let title: String
    public let french: String?
    public let hebrew: String?
    public let units: [VerseCatalogUnitFfi]
}

/// A unit of a book: a chapter, or several (`bereshit-7` is 7–8).
public struct VerseCatalogUnitFfi: Codable, Equatable, Identifiable, Sendable {
    public let id: String
    public let n: Int
    public let title: String
    public let verseCount: Int

    enum CodingKeys: String, CodingKey { case id, n, title, verseCount = "verse_count" }
}

/// A verse block that changed, from `refreshLeafVerses`.
public struct RefreshedVerseBlockFfi: Codable {
    public let blockId: String
    public let content: BlockContentFfi

    enum CodingKeys: String, CodingKey { case blockId = "block_id", content }
}

// ── Typed calls ──────────────────────────────────────────────────────────────
// All three may reach the network (they block on Rust's Tokio runtime):
// call them off the main actor.

public extension PinkhaApi {
    /// The books and units of the ONT Bible that can be quoted.
    func verseCatalog(cacheDir: String) throws -> [VerseCatalogBookFfi] {
        try [VerseCatalogBookFfi].decode(fromJson: ontVerseCatalog(cacheDir: cacheDir))
    }

    /// A new verse block's content for `reference`, its text included.
    func verseBlock(reference: String, cacheDir: String) throws -> BlockContentFfi {
        try BlockContentFfi.decode(fromJson: ontVerseBlock(reference: reference, cacheDir: cacheDir))
    }

    /// The leaf's verse blocks whose text changed in the corpus, already
    /// saved; the caller only updates its copy in memory.
    func refreshVerses(leafId: String, cacheDir: String) throws -> [RefreshedVerseBlockFfi] {
        try [RefreshedVerseBlockFfi].decode(fromJson: refreshLeafVerses(leafId: leafId, cacheDir: cacheDir))
    }
}
