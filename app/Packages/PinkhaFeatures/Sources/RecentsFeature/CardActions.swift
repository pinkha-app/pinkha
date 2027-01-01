import PinkhaFFI
import SwiftUI
import UIKit

/// Something to do with a card. Said once, for the menu UIKit raises on a
/// card of the grid, SwiftUI's on a pinned one, and VoiceOver's list, which
/// must hold everything a drag or a swipe does.
struct CardAction: Identifiable {
    enum Kind {
        case plain, destructive
        case submenu([CardAction])
        /// Drawn apart from what precedes it.
        case section([CardAction])
    }

    let title: String
    var symbol: String?
    var kind: Kind = .plain
    var isDisabled = false
    /// The choice in force, among several.
    var isOn = false
    var run: @MainActor () -> Void = {}

    var id: String { title + (symbol ?? "") }
}

extension UIMenu {
    static func of(_ actions: [CardAction]) -> UIMenu { UIMenu(children: elements(actions)) }

    private static func elements(_ actions: [CardAction]) -> [UIMenuElement] {
        actions.map { action in
            let image = action.symbol.flatMap { UIImage(systemName: $0) }
            switch action.kind {
            case .submenu(let children):
                return UIMenu(title: action.title, image: image, children: elements(children))
            case .section(let children):
                return UIMenu(options: .displayInline, children: elements(children))
            case .plain, .destructive:
                var attributes: UIMenuElement.Attributes = []
                if case .destructive = action.kind { attributes.insert(.destructive) }
                if action.isDisabled { attributes.insert(.disabled) }
                return UIAction(title: action.title, image: image, attributes: attributes, state: action.isOn ? .on : .off) { _ in
                    action.run()
                }
            }
        }
    }
}

/// The same actions in a SwiftUI menu.
struct MenuItems: View {
    let actions: [CardAction]

    var body: some View {
        ForEach(actions) { action in
            switch action.kind {
            case .submenu(let children):
                Menu { MenuItems(actions: children) } label: { MenuLabel(action: action) }
            case .section(let children):
                Divider()
                AnyView(MenuItems(actions: children))
            case .plain where action.isOn:
                Toggle(isOn: .constant(true)) { MenuLabel(action: action) }
            case .plain:
                Button(action: action.run) { MenuLabel(action: action) }.disabled(action.isDisabled)
            case .destructive:
                Button(role: .destructive, action: action.run) { MenuLabel(action: action) }
                    .tint(.red)
                    .disabled(action.isDisabled)
            }
        }
    }
}

private struct MenuLabel: View {
    let action: CardAction

    var body: some View {
        if let symbol = action.symbol {
            Label { Text(verbatim: action.title) } icon: { Image(systemName: symbol) }
        } else {
            Text(verbatim: action.title)
        }
    }
}

struct CardActionsForVoiceOver: ViewModifier {
    let actions: [CardAction]

    /// VoiceOver's list has no second level.
    static func flat(_ actions: [CardAction]) -> [CardAction] {
        actions.filter { !$0.isDisabled }.flatMap { action -> [CardAction] in
            switch action.kind {
            case .plain, .destructive: [action]
            case .section(let children): flat(children)
            case .submenu(let children):
                flat(children).map { child in
                    CardAction(title: "\(action.title) \(child.title)", kind: child.kind, run: child.run)
                }
            }
        }
    }

    func body(content: Content) -> some View {
        content.accessibilityActions {
            ForEach(Self.flat(actions)) { action in
                Button(action: action.run) { Text(verbatim: action.title) }
            }
        }
    }
}
