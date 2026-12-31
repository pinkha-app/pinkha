import Foundation
import Testing
@testable import BookFeature

/// Undo and redo for a book's description, written in place (#650).
@Suite("Typing history — a book's description")
struct TypingHistoryTests {

    private let start = Date(timeIntervalSinceReferenceDate: 0)

    @Test func aBurstOfTypingIsOneStep() {
        var history = TypingHistory<String>(burst: 0.3)
        history.record("", at: start)
        history.record("R", at: start.addingTimeInterval(0.1))
        history.record("Re", at: start.addingTimeInterval(0.2))
        #expect(history.undo(from: "Rea") == "")
        #expect(!history.canUndo)
    }

    @Test func aPauseOpensANewStep() {
        var history = TypingHistory<String>(burst: 0.3)
        history.record("", at: start)
        history.record("Read", at: start.addingTimeInterval(2))
        #expect(history.undo(from: "Read slowly") == "Read")
        #expect(history.undo(from: "Read") == "")
    }

    @Test func redoGivesBackWhatUndoTook() {
        var history = TypingHistory<String>()
        history.record("", at: start)
        let undone = history.undo(from: "Read")
        #expect(undone == "")
        #expect(history.redo(from: "") == "Read")
        #expect(!history.canRedo)
    }

    @Test func typingAfterAnUndoForgetsTheRedo() {
        var history = TypingHistory<String>()
        history.record("", at: start)
        _ = history.undo(from: "Read")
        history.record("", at: start.addingTimeInterval(5))
        #expect(!history.canRedo)
    }

    @Test func nothingToUndoGivesNothing() {
        var history = TypingHistory<String>()
        #expect(history.undo(from: "Read") == nil)
        #expect(history.redo(from: "Read") == nil)
    }

    @Test func aResetForgetsEveryStep() {
        var history = TypingHistory<String>()
        history.record("", at: start)
        history.reset()
        #expect(!history.canUndo)
    }
}
