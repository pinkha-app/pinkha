import Foundation

/// Undo and redo for one field edited in place — a book's description.
/// A burst of typing is one step, as in a leaf: a change that comes within
/// `burst` of the previous one joins it instead of opening a new step.
struct TypingHistory<Value: Equatable> {
    private(set) var past: [Value] = []
    private(set) var future: [Value] = []
    private var lastChange: Date?
    let burst: TimeInterval

    init(burst: TimeInterval = 0.3) {
        self.burst = burst
    }

    var canUndo: Bool { !past.isEmpty }
    var canRedo: Bool { !future.isEmpty }

    /// The field went from `old` to something else. A new change forgets
    /// what could be redone.
    mutating func record(_ old: Value, at now: Date = Date()) {
        defer { lastChange = now }
        future.removeAll()
        if let lastChange, now.timeIntervalSince(lastChange) < burst, !past.isEmpty { return }
        if past.last != old { past.append(old) }
    }

    /// The value to show instead of `current`; `nil` when there is nothing
    /// left to undo.
    mutating func undo(from current: Value) -> Value? {
        guard let previous = past.popLast() else { return nil }
        future.append(current)
        lastChange = nil
        return previous
    }

    mutating func redo(from current: Value) -> Value? {
        guard let next = future.popLast() else { return nil }
        past.append(current)
        lastChange = nil
        return next
    }

    /// A new value from outside — the book read again: the steps no longer
    /// lead back to it.
    mutating func reset() {
        past.removeAll()
        future.removeAll()
        lastChange = nil
    }
}
