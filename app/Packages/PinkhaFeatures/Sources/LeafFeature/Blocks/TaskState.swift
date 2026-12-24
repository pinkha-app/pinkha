import SwiftUI

/// The states of a task the menu offers, as the character in its box. Any
/// other character a file has (`[?]`, `[!]`…) is shown as it is, and kept.
enum TaskState: String, CaseIterable {
    case open = " ", inProgress = "/", done = "x", cancelled = "-"

    /// Rust's `domain::task`: nothing is left to do.
    static func isOver(_ state: String) -> Bool { [done.rawValue, cancelled.rawValue].contains(state) }

    var label: LocalizedStringKey {
        switch self {
        case .open:       return "To do"
        case .inProgress: return "In progress"
        case .done:       return "Done"
        case .cancelled:  return "Cancelled"
        }
    }

    var symbol: String {
        switch self {
        case .open:       return "square"
        case .inProgress: return "square.lefthalf.filled"
        case .done:       return "checkmark.square.fill"
        case .cancelled:  return "minus.square.fill"
        }
    }
}

struct TaskBox: View {
    let state: String
    /// The size of the text beside it. The box is larger: what tells one state
    /// from another is a small sign inside it.
    let textSize: CGFloat

    private var side: CGFloat { textSize * 1.3 }

    var body: some View {
        Group {
            if let known = TaskState(rawValue: state) {
                Image(systemName: known.symbol)
            } else {
                Image(systemName: "square").overlay {
                    Text(verbatim: state).font(.system(size: side * 0.65, weight: .heavy)).minimumScaleFactor(0.5)
                }
            }
        }
        .font(.system(size: side))
        // Its middle stays on the middle of the first line.
        .padding(.vertical, (textSize - side) / 2)
    }
}
