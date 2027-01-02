#if canImport(UIKit)
import SwiftUI
import PinkhaCore
import UIKit

/// Keeps a page's lines to a readable length on a wide window: a leaf, and on
/// the Mac the other full pages too (a book, a shelf, Search, Inbox). The text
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
public struct ReadableColumn: ViewModifier {
    /// Body-font sizes per line: about 75 characters of running text.
    static let emsPerLine: CGFloat = 38

    /// False leaves the page its whole width: a table wants it. A parameter
    /// and not a branch, so that the page is not rebuilt when it changes.
    var isEnabled = true
    /// Under a navigation title, the column starts where the title does: the
    /// title does not move with a content margin.
    var startsAtLeading = false

    public init(isEnabled: Bool = true, startsAtLeading: Bool = false) {
        self.isEnabled = isEnabled
        self.startsAtLeading = startsAtLeading
    }

    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.dynamicTypeSize) private var textSize
    @State private var room = Room()

    /// The list's visible width, and what the safe area hides on each side.
    struct Room: Equatable {
        var width: CGFloat = 0
        var hiddenLeading: CGFloat = 0
        var hiddenTrailing: CGFloat = 0
    }

    public func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .phone {
            content
        } else {
            let margin = isEnabled
                ? Self.margin(forWidth: room.width, lineWidth: lineWidth, isRegular: sizeClass == .regular)
                : 0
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
                .contentMargins(.leading, room.hiddenLeading + (startsAtLeading ? 0 : margin),
                                for: .scrollContent)
                .contentMargins(.trailing, room.hiddenTrailing + (startsAtLeading ? 2 * margin : margin),
                                for: .scrollContent)
                .environment(\.readableColumnMargin, startsAtLeading ? 0 : margin)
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

    public static func lineWidth(bodyPointSize: CGFloat) -> CGFloat {
        bodyPointSize * emsPerLine
    }

    /// The margin on each side that brings the column down to `lineWidth`.
    /// None in a narrow window, where the rows' own insets already suffice.
    public static func margin(forWidth width: CGFloat, lineWidth: CGFloat, isRegular: Bool) -> CGFloat {
        guard isRegular else { return 0 }
        return max(0, ((width - lineWidth) / 2).rounded(.down))
    }
}

public extension EnvironmentValues {
    /// The margin `ReadableColumn` puts on each side of a page, so a cover or
    /// a bar can reach past it to the panel's edges. Zero on an iPhone.
    @Entry var readableColumnMargin: CGFloat = 0
}

public extension View {
    /// The leaf's column for a page that is not a leaf, on the Mac: the iPad
    /// keeps its pages as they are.
    @ViewBuilder
    func macReadablePage(isEnabled: Bool = true, startsAtLeading: Bool = false) -> some View {
        if Platform.isMac {
            modifier(ReadableColumn(isEnabled: isEnabled, startsAtLeading: startsAtLeading))
        } else {
            self
        }
    }
}

/// A bar's material, to the panel's edges from inside the column.
public struct ColumnWideBar: View {
    @Environment(\.readableColumnMargin) private var margin
    @Environment(\.isParchment) private var isParchment

    public init() {}

    public var body: some View {
        // The system's material is white, and shows as a band on the paper.
        Rectangle().fill(isParchment ? AnyShapeStyle(Parchment.page) : AnyShapeStyle(.bar)).padding(.horizontal, -margin)
    }
}
#endif
