import SwiftUI
import PinkhaCore
import UIKit

/// Keeps a leaf's lines to a readable length on a wide window: the text
/// stays in a centred column, and the page's paper still fills the window.
///
/// Margins on the scroll content, not a frame on the list: the scroll bar
/// stays at the window's edge, and a scroll anywhere in the window — margins
/// included — moves the text.
///
/// The column is measured in the body font, not in points: the Mac's body
/// text is 13 pt where the iPad's is 17, and a larger text size widens the
/// column with it, so a line keeps about the same number of characters.
///
/// An iPhone never gets the modifier. The idiom does not change while the
/// app runs, so the branch is taken once and the list is never rebuilt.
struct ReadableColumn: ViewModifier {
    /// Body-font sizes per line: about 75 characters of running text.
    static let emsPerLine: CGFloat = 38

    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.dynamicTypeSize) private var textSize
    @State private var room = Room()

    /// The list's visible width, and what the safe area hides on each side.
    struct Room: Equatable {
        var width: CGFloat = 0
        var hiddenLeading: CGFloat = 0
        var hiddenTrailing: CGFloat = 0
    }

    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .phone {
            content
        } else {
            let margin = Self.margin(forWidth: room.width, lineWidth: lineWidth, isRegular: sizeClass == .regular)
            content
                .onGeometryChange(for: Room.self) { proxy in
                    Room(width: proxy.size.width,
                         hiddenLeading: proxy.safeAreaInsets.leading,
                         hiddenTrailing: proxy.safeAreaInsets.trailing)
                } action: { room = $0 }
                // A content margin replaces the safe area instead of adding to
                // it. In a split view the detail runs under the list column
                // (380 pt of leading safe area on the Mac, measured 2026-12-24):
                // a margin alone put the text's first quarter under that column.
                .contentMargins(.leading, room.hiddenLeading + margin, for: .scrollContent)
                .contentMargins(.trailing, room.hiddenTrailing + margin, for: .scrollContent)
                .environment(\.readableColumnMargin, margin)
        }
    }

    private var lineWidth: CGFloat {
        // The Mac has no Dynamic Type: its body follows `MacTextSize`.
        if UIDevice.current.userInterfaceIdiom == .mac {
            return Self.lineWidth(bodyPointSize: UIFont.pinkhaPreferred(forTextStyle: .body).pointSize)
        }
        let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(textSize))
        let body = UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits)
        return Self.lineWidth(bodyPointSize: body.pointSize)
    }

    static func lineWidth(bodyPointSize: CGFloat) -> CGFloat {
        bodyPointSize * emsPerLine
    }

    /// The margin on each side that brings the column down to `lineWidth`.
    /// None in a narrow window, where the rows' own insets already suffice.
    static func margin(forWidth width: CGFloat, lineWidth: CGFloat, isRegular: Bool) -> CGFloat {
        guard isRegular else { return 0 }
        return max(0, ((width - lineWidth) / 2).rounded(.down))
    }
}

extension EnvironmentValues {
    /// The margin `ReadableColumn` puts on each side of a leaf's text, so a
    /// cover can reach past it to the panel's edges. Zero on an iPhone.
    @Entry var readableColumnMargin: CGFloat = 0
}
