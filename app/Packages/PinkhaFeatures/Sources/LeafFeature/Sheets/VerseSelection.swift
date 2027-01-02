/// The verses chosen in a unit: one, or everything between two.
struct VerseSelection: Equatable {
    private(set) var first = 1
    private(set) var last = 1
    /// The verse touched last, waiting for the other end.
    private var pending: Int?

    func contains(_ verse: Int) -> Bool { (first...last).contains(verse) }

    /// A first touch takes a verse, a second one takes everything up to it,
    /// a third starts again.
    mutating func touch(_ verse: Int) {
        if let other = pending, other != verse {
            (first, last) = (min(other, verse), max(other, verse))
            pending = nil
        } else {
            (first, last) = (verse, verse)
            pending = verse
        }
    }

    mutating func start(at verse: Int) { set(verse, max(last, verse)) }
    mutating func end(at verse: Int) { set(min(first, verse), verse) }

    private mutating func set(_ first: Int, _ last: Int) {
        (self.first, self.last, pending) = (first, last, nil)
    }

    /// `1-3`, or `7`: the form the ONT site reads after `?v=`.
    var query: String { first == last ? "\(first)" : "\(first)-\(last)" }
}
