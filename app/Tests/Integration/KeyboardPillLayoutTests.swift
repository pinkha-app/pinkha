import Testing
import SwiftUI
import UIKit
@testable import PinkhaRichText

// The keyboard pill keeps « Line Break » and « Hide Keyboard » at its
// trailing edge while the other tools scroll beside them (#531).

@MainActor
@Suite("Keyboard pill — the pinned buttons")
struct KeyboardPillLayoutTests {

    private struct Pill {
        let accessory: UIView
        let tools: UIScrollView
        let pinned: UIView

        @MainActor
        init(width: CGFloat) throws {
            let editor = RichTextEditor(
                spans: .constant([]), isFocused: .constant(false),
                onSave: nil, onNewBlock: nil, onDeleteBloc: nil, onConvert: nil)
            accessory = RichTextEditorCoordinator(parent: editor).makeToolbar()
            accessory.frame.size.width = width
            accessory.layoutIfNeeded()
            let all = Self.descendants(of: accessory)
            tools = try #require(all.first { $0.accessibilityIdentifier == "keyboard-pill-tools" } as? UIScrollView)
            pinned = try #require(all.first { $0.accessibilityIdentifier == "keyboard-pill-pinned" })
        }

        static func descendants(of view: UIView) -> [UIView] {
            view.subviews.flatMap { [$0] + descendants(of: $0) }
        }

        func frame(of view: UIView) -> CGRect { view.convert(view.bounds, to: accessory) }
        var pinnedLabels: [String?] { pinned.subviews.compactMap { $0 as? UIButton }.map(\.accessibilityLabel) }
    }

    /// iPhone SE, Pro, Pro Max, a phone in landscape, an iPad.
    @Test(arguments: [320, 402, 440, 874, 1032] as [CGFloat])
    func theyStayWholeAtTheTrailingEdge(width: CGFloat) throws {
        let pill = try Pill(width: width)
        let pinned = pill.frame(of: pill.pinned)
        let tools = pill.frame(of: pill.tools)

        #expect(pill.pinned.subviews.compactMap { $0 as? UIButton }.count == 2)
        #expect(pinned.maxX <= width)
        #expect(pinned.maxX > width - 12)
        #expect(tools.maxX <= pinned.minX, "a tool can slide under a pinned button")
        #expect(tools.width >= 124, "fewer than two tools show")
        for button in pill.pinned.subviews where button is UIButton {
            #expect(pinned.contains(pill.frame(of: button)))
            #expect(button.bounds.width >= 44)
        }
    }

    @Test func theyDoNotMoveWhenTheToolsScroll() throws {
        let pill = try Pill(width: 402)
        #expect(pill.tools.contentSize.width > pill.tools.bounds.width)
        let before = pill.frame(of: pill.pinned)
        pill.tools.contentOffset.x = pill.tools.contentSize.width - pill.tools.bounds.width
        pill.accessory.layoutIfNeeded()
        #expect(pill.frame(of: pill.pinned) == before)
    }
}
