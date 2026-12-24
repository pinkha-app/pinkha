import Testing
import UIKit
@testable import RecentsFeature

/// One list of actions, said three ways: what the menu nests, VoiceOver must
/// offer flat, and nothing may be lost on the way.
@MainActor
@Suite("Recents — the actions of a card")
struct CardActionsTests {
    private func sample(_ ran: @escaping @MainActor (String) -> Void = { _ in }) -> [CardAction] {
        [
            CardAction(title: "Pin") { ran("pin") },
            CardAction(title: "Move to", kind: .submenu([
                CardAction(title: "Garden") { ran("garden") },
                CardAction(title: "", kind: .section([CardAction(title: "New group…") { ran("new") }])),
            ])),
            CardAction(title: "", kind: .section([
                CardAction(title: "Close", kind: .destructive) { ran("close") },
                CardAction(title: "Close others", kind: .destructive, isDisabled: true),
            ])),
        ]
    }

    @Test func voiceOverGetsEveryActionThatWorksInOneList() {
        var ran: [String] = []
        let flat = CardActionsForVoiceOver.flat(sample { ran.append($0) })
        #expect(flat.map(\.title) == ["Pin", "Move to Garden", "Move to New group…", "Close"])
        flat.forEach { $0.run() }
        #expect(ran == ["pin", "garden", "new", "close"])
    }

    @Test func theMenuKeepsItsLevelsItsRedAndWhatIsOff() throws {
        let menu = UIMenu.of(sample())
        let move = try #require(menu.children[1] as? UIMenu)
        #expect(move.title == "Move to")
        #expect(move.children.count == 2)
        let last = try #require(menu.children[2] as? UIMenu)
        #expect(last.options.contains(.displayInline))
        let closing = last.children.compactMap { $0 as? UIAction }
        #expect(closing.allSatisfy { $0.attributes.contains(.destructive) })
        #expect(closing[0].attributes.contains(.disabled) == false)
        #expect(closing[1].attributes.contains(.disabled))
    }
}
