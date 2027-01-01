import SwiftUI
import UIKit

/// The menu of the pill: held, the pill alone grows, then its menu comes out.
///
/// An invisible button. `contextMenu` lifts the whole view that carries it
/// and dims the page; a button only opens its menu. It stays out of the
/// bar's glass, or the system turns all of it into the menu.
///
/// The bar's own gesture says when: left to the button, the long press kept
/// the touch, and the pill no longer grew under the finger.
struct LensMenu: UIViewRepresentable {
    let presenter: Presenter
    let actions: @MainActor () -> [CardAction]

    func makeUIView(context: Context) -> UIButton {
        let button = UIButton(type: .custom)
        let presenter = presenter
        button.showsMenuAsPrimaryAction = true
        button.preferredMenuElementOrder = .fixed
        // Made when it opens: it says what is true then.
        button.menu = UIMenu(children: [
            UIDeferredMenuElement.uncached { done in
                MainActor.assumeIsolated { done(UIMenu.of(presenter.actions()).children) }
            }
        ])
        button.isAccessibilityElement = false
        presenter.button = button
        return button
    }

    func updateUIView(_ button: UIButton, context: Context) { presenter.actions = actions }

    @MainActor
    final class Presenter {
        fileprivate weak var button: UIButton?
        fileprivate var actions: @MainActor () -> [CardAction] = { [] }

        func present() { button?.performPrimaryAction() }
    }
}
