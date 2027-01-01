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

    func makeUIView(context: Context) -> MenuButton {
        let button = MenuButton(type: .custom)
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

    func updateUIView(_ button: MenuButton, context: Context) { presenter.actions = actions }

    /// A button that knows whether its menu is on screen.
    final class MenuButton: UIButton {
        fileprivate private(set) var isMenuShown = false

        override func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, willDisplayMenuFor configuration: UIContextMenuConfiguration,
            animator: (any UIContextMenuInteractionAnimating)?
        ) {
            super.contextMenuInteraction(interaction, willDisplayMenuFor: configuration, animator: animator)
            isMenuShown = true
        }

        override func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration,
            animator: (any UIContextMenuInteractionAnimating)?
        ) {
            super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
            isMenuShown = false
        }
    }

    @MainActor
    final class Presenter {
        fileprivate weak var button: MenuButton?
        fileprivate var actions: @MainActor () -> [CardAction] = { [] }

        private let holdFeedback = UIImpactFeedbackGenerator(style: .light)
        private let openingFeedback = UIImpactFeedbackGenerator(style: .medium)

        /// Wakes the engine at the contact: the first tick came late.
        func prepareFeedback() {
            holdFeedback.prepare()
            openingFeedback.prepare()
        }

        /// « Understood, keep holding. »
        func confirmHold() { holdFeedback.impactOccurred() }

        /// While the menu before is still closing, the system ignores the
        /// opening without a word, and the long press looked lost: asked
        /// again, for as long as that takes.
        func present(withHaptics: Bool) {
            if withHaptics { openingFeedback.impactOccurred() }
            Task { @MainActor in
                for _ in 0..<6 {
                    guard let button, !button.isMenuShown else { return }
                    button.performPrimaryAction()
                    try? await Task.sleep(for: .milliseconds(90))
                }
            }
        }
    }
}
