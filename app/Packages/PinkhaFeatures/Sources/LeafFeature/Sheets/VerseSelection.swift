import PinkhaFFI

/// The verses ticked in a unit. One rule: a touch ticks a verse, another one
/// unticks it, and no touch ever changes the other verses.
struct VerseSelection: Equatable {
    private(set) var verses: Set<Int> = []

    init() {}

    /// The verses a passage already quotes.
    init(of passage: VersePassageFfi?) { verses = Set(passage?.verses.map(\.n) ?? []) }

    var isEmpty: Bool { verses.isEmpty }
    func contains(_ verse: Int) -> Bool { verses.contains(verse) }

    mutating func toggle(_ verse: Int) { verses.formSymmetricDifference([verse]) }
    mutating func take(all verses: [Int]) { self.verses = Set(verses) }
    mutating func set(_ range: ClosedRange<Int>, ticked: Bool) {
        if ticked { verses.formUnion(range) } else { verses.subtract(range) }
    }
    mutating func clear() { verses = [] }

    /// `1-3, 7`, to read.
    var label: String { VersePassageFfi.ranges(of: verses) }
    /// `1-3,7`: the form the ONT site and app read after `?v=`.
    var query: String { VersePassageFfi.ranges(of: verses, separator: ",") }
}

/// What a held finger does: the verse it starts on sets whether it ticks or
/// unticks, and every verse up to the one under it follows. Going back gives
/// the verses it leaves their state from before.
struct VerseSweep {
    private let before: VerseSelection
    private let start: Int
    private let ticks: Bool

    init(from verse: Int, in selection: VerseSelection) {
        (before, start, ticks) = (selection, verse, !selection.contains(verse))
    }

    func selection(upTo verse: Int) -> VerseSelection {
        var selection = before
        selection.set(min(start, verse)...max(start, verse), ticked: ticks)
        return selection
    }
}
