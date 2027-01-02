import PinkhaDesignSystem
import SwiftUI
import UIKit

/// Carries a card's menu and its drag, both UIKit's, on one view.
///
/// SwiftUI's own pair cannot be told what to lift (the page without its
/// title), nor where a card dropped or let go must return: it flew back to
/// the place it was taken from, over the cards that had moved into it.
struct CardHost<Content: View>: UIViewRepresentable {
    let card: String
    let canDrag: Bool
    /// The page alone, for the drag and the menu to raise.
    let image: @MainActor () -> UIImage?
    let menu: @MainActor () -> UIMenu?
    /// The menu raised the page, or put it back.
    let menuRaised: @MainActor (Bool) -> Void
    /// Where the finger took it, in the window.
    let lifted: @MainActor (CGPoint) -> Void
    let began: @MainActor () -> Void
    let ended: @MainActor () -> Void
    /// The centre of the place it now has, in the window.
    let slotCenter: @MainActor () -> CGPoint?
    @ViewBuilder let content: () -> Content

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UIView {
        let hosting = UIHostingController(rootView: content())
        hosting.view.backgroundColor = .clear
        hosting.safeAreaRegions = []
        hosting.sizingOptions = .intrinsicContentSize
        context.coordinator.hosting = hosting

        let view = UIView()
        view.backgroundColor = .clear
        hosting.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(hosting.view)
        NSLayoutConstraint.activate([
            hosting.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            hosting.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            hosting.view.topAnchor.constraint(equalTo: view.topAnchor),
            hosting.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        let drag = UIDragInteraction(delegate: context.coordinator)
        drag.isEnabled = canDrag
        context.coordinator.drag = drag
        view.addInteraction(UIContextMenuInteraction(delegate: context.coordinator))
        view.addInteraction(drag)
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.host = self
        context.coordinator.hosting?.rootView = content()
        context.coordinator.drag?.isEnabled = canDrag
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIView, context: Context) -> CGSize? {
        guard let hosting = context.coordinator.hosting else { return nil }
        let width = proposal.width ?? RecentsView.minimumCardWidth
        return hosting.sizeThatFits(in: CGSize(width: width, height: .greatestFiniteMagnitude))
    }

    @MainActor
    final class Coordinator: NSObject, UIDragInteractionDelegate, UIContextMenuInteractionDelegate {
        var host: CardHost
        var hosting: UIHostingController<Content>?
        var drag: UIDragInteraction?

        init(_ host: CardHost) { self.host = host }

        private func lifted(from view: UIView?) -> (face: UIImageView, path: UIBezierPath, center: CGPoint)? {
            guard let view, view.window != nil, let image = host.image() else { return nil }
            let face = UIImageView(image: image)
            face.frame = CGRect(origin: .zero, size: image.size)
            return (
                face, UIBezierPath(roundedRect: face.bounds, cornerRadius: PinkhaRadius.page),
                CGPoint(x: view.bounds.midX, y: image.size.height / 2))
        }

        // MARK: The menu

        func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint
        ) -> UIContextMenuConfiguration? {
            guard host.menu() != nil else { return nil }
            return UIContextMenuConfiguration(actionProvider: { [weak self] _ in self?.host.menu() })
        }

        func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
            highlightPreviewForItemWithIdentifier identifier: any NSCopying
        ) -> UITargetedPreview? { menuPreview(of: interaction.view) }

        func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
            dismissalPreviewForItemWithIdentifier identifier: any NSCopying
        ) -> UITargetedPreview? { menuPreview(of: interaction.view) }

        func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, willDisplayMenuFor configuration: UIContextMenuConfiguration,
            animator: (any UIContextMenuInteractionAnimating)?
        ) { host.menuRaised(true) }

        func contextMenuInteraction(
            _ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration,
            animator: (any UIContextMenuInteractionAnimating)?
        ) {
            guard let animator else { return host.menuRaised(false) }
            animator.addCompletion { [weak self] in self?.host.menuRaised(false) }
        }

        private func menuPreview(of view: UIView?) -> UITargetedPreview? {
            guard let view, let lifted = lifted(from: view) else { return nil }
            let parameters = UIPreviewParameters()
            parameters.backgroundColor = .clear
            parameters.visiblePath = lifted.path
            return UITargetedPreview(
                view: lifted.face, parameters: parameters,
                target: UIPreviewTarget(container: view, center: lifted.center))
        }

        // MARK: The drag

        func dragInteraction(
            _ interaction: UIDragInteraction, itemsForBeginning session: any UIDragSession
        ) -> [UIDragItem] {
            if let view = interaction.view { host.lifted(view.convert(session.location(in: view), to: nil)) }
            let item = UIDragItem(itemProvider: NSItemProvider(object: host.card as NSString))
            item.localObject = host.card
            return [item]
        }

        func dragInteraction(
            _ interaction: UIDragInteraction, previewForLifting item: UIDragItem, session: any UIDragSession
        ) -> UITargetedDragPreview? {
            guard let view = interaction.view, let lifted = lifted(from: view) else { return nil }
            let parameters = UIDragPreviewParameters()
            parameters.backgroundColor = .clear
            parameters.visiblePath = lifted.path
            return UITargetedDragPreview(
                view: lifted.face, parameters: parameters,
                target: UIDragPreviewTarget(container: view, center: lifted.center))
        }

        func dragInteraction(
            _ interaction: UIDragInteraction, previewForCancelling item: UIDragItem,
            withDefault defaultPreview: UITargetedDragPreview
        ) -> UITargetedDragPreview? {
            guard let window = interaction.view?.window, let center = host.slotCenter() else { return defaultPreview }
            return defaultPreview.retargetedPreview(with: UIDragPreviewTarget(container: window, center: center))
        }

        /// The card keeps its size under the finger.
        func dragInteraction(
            _ interaction: UIDragInteraction, prefersFullSizePreviewsFor session: any UIDragSession
        ) -> Bool { true }

        /// A card is a place in this screen, not something to drop elsewhere.
        func dragInteraction(
            _ interaction: UIDragInteraction, sessionIsRestrictedToDraggingApplication session: any UIDragSession
        ) -> Bool { true }

        func dragInteraction(_ interaction: UIDragInteraction, sessionWillBegin session: any UIDragSession) {
            host.began()
        }

        func dragInteraction(
            _ interaction: UIDragInteraction, item: UIDragItem, willAnimateCancelWith animator: any UIDragAnimating
        ) {
            animator.addCompletion { [weak self] _ in self?.host.ended() }
        }

        /// The net under the two others: a session that ends with no
        /// animation at all would leave a hole in the grid.
        func dragInteraction(
            _ interaction: UIDragInteraction, session: any UIDragSession, didEndWith operation: UIDropOperation
        ) {
            Task { @MainActor [weak self] in
                try? await Task.sleep(for: .milliseconds(900))
                self?.host.ended()
            }
        }
    }
}

/// Over the whole screen while a card is held: follows the finger, and sends
/// the dropped card to the place it was given.
struct DropCatcher: UIViewRepresentable {
    let isActive: Bool
    let moved: @MainActor (CGPoint) -> Void
    let slotCenter: @MainActor () -> CGPoint?
    let dropped: @MainActor () -> Void
    let landed: @MainActor () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = isActive
        view.addInteraction(UIDropInteraction(delegate: context.coordinator))
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.catcher = self
        view.isUserInteractionEnabled = isActive
    }

    @MainActor
    final class Coordinator: NSObject, UIDropInteractionDelegate {
        var catcher: DropCatcher

        init(_ catcher: DropCatcher) { self.catcher = catcher }

        func dropInteraction(_ interaction: UIDropInteraction, canHandle session: any UIDropSession) -> Bool {
            session.localDragSession != nil
        }

        func dropInteraction(
            _ interaction: UIDropInteraction, sessionDidUpdate session: any UIDropSession
        ) -> UIDropProposal {
            if let view = interaction.view { catcher.moved(view.convert(session.location(in: view), to: nil)) }
            let proposal = UIDropProposal(operation: .move)
            proposal.prefersFullSizePreview = true
            return proposal
        }

        func dropInteraction(_ interaction: UIDropInteraction, performDrop session: any UIDropSession) {
            catcher.dropped()
        }

        func dropInteraction(
            _ interaction: UIDropInteraction, previewForDropping item: UIDragItem,
            withDefault defaultPreview: UITargetedDragPreview
        ) -> UITargetedDragPreview? {
            guard let view = interaction.view, let center = catcher.slotCenter() else { return defaultPreview }
            return defaultPreview.retargetedPreview(
                with: UIDragPreviewTarget(container: view, center: view.convert(center, from: nil)))
        }

        func dropInteraction(
            _ interaction: UIDropInteraction, item: UIDragItem, willAnimateDropWith animator: any UIDragAnimating
        ) {
            animator.addCompletion { [weak self] _ in self?.catcher.landed() }
        }

        func dropInteraction(_ interaction: UIDropInteraction, concludeDrop session: any UIDropSession) {
            catcher.landed()
        }
    }
}
