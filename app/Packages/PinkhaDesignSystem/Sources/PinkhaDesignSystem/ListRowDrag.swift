#if canImport(UIKit)
import PinkhaCore
import SwiftUI
import UIKit

/// What a list row is while it is dragged, and what may be dropped on it.
public struct ListRowDrag {
    private(set) var leafId: String?
    private(set) var icon: String?
    private(set) var symbolWithoutIcon: String
    private(set) var title: String
    private(set) var onDropLeaf: (@MainActor (String) -> Void)?

    /// - Parameters:
    ///   - leafId: set when the row is a leaf, which a shelf can take.
    ///   - onDropLeaf: set when the row takes leaves.
    public init(
        leafId: String? = nil, icon: String?, symbolWithoutIcon: String, title: String,
        onDropLeaf: (@MainActor (String) -> Void)? = nil
    ) {
        self.leafId = leafId
        self.icon = icon
        self.symbolWithoutIcon = symbolWithoutIcon
        self.title = title
        self.onDropLeaf = onDropLeaf
    }
}

extension View {
    /// Drags the row as a small card, and lets a leaf be dropped on it when
    /// it takes one.
    ///
    /// Through UIKit because a `List` whose rows can be reordered keeps the
    /// drop for itself: `onDrop` and `dropDestination` are never called on a
    /// row (measured on iOS 27 with every pair of SwiftUI modifiers, #785).
    public func listRowDrag(_ drag: ListRowDrag) -> some View {
        background(RowMark(drag: drag).accessibilityHidden(true))
    }
}

private struct RowMark: UIViewRepresentable {
    let drag: ListRowDrag

    func makeUIView(context: Context) -> RowMarkView { RowMarkView(drag: drag) }
    func updateUIView(_ view: RowMarkView, context: Context) {
        view.drag = drag
        view.joinList()
    }
}

/// Tells the list's drag and drop which row a cell holds.
private final class RowMarkView: UIView {
    var drag: ListRowDrag

    init(drag: ListRowDrag) {
        self.drag = drag
        super.init(frame: .zero)
        isUserInteractionEnabled = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        joinList()
    }

    func joinList() {
        guard window != nil else { return }
        var ancestor = superview
        while let view = ancestor, !(view is UICollectionView) { ancestor = view.superview }
        (ancestor as? UICollectionView).map(ListDragCoordinator.attach)
    }

    static func first(in view: UIView?) -> RowMarkView? {
        guard let view else { return nil }
        return (view as? RowMarkView) ?? view.subviews.lazy.compactMap { first(in: $0) }.first
    }
}

/// Stands before SwiftUI's own drag and drop delegate: it takes the drop of a
/// leaf on a row that wants it, and hands everything else over.
@MainActor
private final class ListDragCoordinator: NSObject, UICollectionViewDragDelegate, UICollectionViewDropDelegate {
    private static var key: UInt8 = 0
    private static let cornerRadius: CGFloat = 16
    private static let widestCard: CGFloat = 300

    // Weak as UIKit's own references are. Read by `responds(to:)`, which
    // UIKit calls on the main thread.
    nonisolated(unsafe) private weak var drag: (NSObject & UICollectionViewDragDelegate)?
    nonisolated(unsafe) private weak var drop: (NSObject & UICollectionViewDropDelegate)?

    private var heldRow: ListRowDrag?
    private var draggedLeaf: String?
    /// A hosted view does not keep its controller.
    private var cards: [UIViewController] = []
    private weak var target: RowMarkView?
    private let highlight = TargetHighlight()

    static func attach(to list: UICollectionView) {
        let known = objc_getAssociatedObject(list, &key) as? ListDragCoordinator
        let coordinator = known ?? ListDragCoordinator()
        if known == nil {
            objc_setAssociatedObject(list, &key, coordinator, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        // SwiftUI may set its own again.
        if list.dragDelegate !== coordinator, let own = list.dragDelegate as? NSObject & UICollectionViewDragDelegate {
            coordinator.drag = own
            list.dragDelegate = coordinator
        }
        if list.dropDelegate !== coordinator, let own = list.dropDelegate as? NSObject & UICollectionViewDropDelegate {
            coordinator.drop = own
            list.dropDelegate = coordinator
        }
    }

    // ── Everything not written below goes to SwiftUI ──────────────────────

    nonisolated override func responds(to selector: Selector!) -> Bool {
        super.responds(to: selector) || drag?.responds(to: selector) == true || drop?.responds(to: selector) == true
    }

    nonisolated override func forwardingTarget(for selector: Selector!) -> Any? {
        if let drag, drag.responds(to: selector) { return drag }
        if let drop, drop.responds(to: selector) { return drop }
        return super.forwardingTarget(for: selector)
    }

    // ── Drag ──────────────────────────────────────────────────────────────

    func collectionView(
        _ list: UICollectionView, itemsForBeginning session: UIDragSession, at indexPath: IndexPath
    ) -> [UIDragItem] {
        heldRow = RowMarkView.first(in: list.cellForItem(at: indexPath))?.drag
        return drag?.collectionView(list, itemsForBeginning: session, at: indexPath) ?? []
    }

    /// SwiftUI gives no item for a row that is only reordered: UIKit makes
    /// one, first seen here.
    func collectionView(_ list: UICollectionView, dragSessionWillBegin session: UIDragSession) {
        draggedLeaf = nil
        cards = []
        // Several rows at once: which item is which row is not known.
        if session.items.count == 1, let item = session.items.first, let row = heldRow {
            draggedLeaf = row.leafId
            let traits = list.traitCollection
            item.previewProvider = { [weak self] in self?.card(for: row, traits: traits) }
        }
        drag?.collectionView?(list, dragSessionWillBegin: session)
    }

    func collectionView(
        _ list: UICollectionView, dragPreviewParametersForItemAt indexPath: IndexPath
    ) -> UIDragPreviewParameters? {
        guard let cell = list.cellForItem(at: indexPath), RowMarkView.first(in: cell) != nil else {
            return drag?.collectionView?(list, dragPreviewParametersForItemAt: indexPath)
        }
        // SwiftUI cuts the row as it stands in its section: square corners
        // on the side of its neighbours.
        return Self.parameters(size: cell.bounds.size, traits: list.traitCollection)
    }

    func collectionView(_ list: UICollectionView, dragSessionDidEnd session: UIDragSession) {
        aim(at: nil)
        draggedLeaf = nil
        cards = []
        drag?.collectionView?(list, dragSessionDidEnd: session)
    }

    // ── Drop ──────────────────────────────────────────────────────────────

    func collectionView(
        _ list: UICollectionView, dropSessionDidUpdate session: UIDropSession,
        withDestinationIndexPath destination: IndexPath?
    ) -> UICollectionViewDropProposal {
        if leaf(in: session) != nil, let mark = taker(in: list, at: session.location(in: list)) {
            aim(at: mark)
            return UICollectionViewDropProposal(operation: .move, intent: .unspecified)
        }
        aim(at: nil)
        return drop?.collectionView?(list, dropSessionDidUpdate: session, withDestinationIndexPath: destination)
            ?? UICollectionViewDropProposal(operation: .cancel)
    }

    func collectionView(_ list: UICollectionView, dropSessionDidExit session: UIDropSession) {
        aim(at: nil)
        drop?.collectionView?(list, dropSessionDidExit: session)
    }

    func collectionView(_ list: UICollectionView, performDropWith coordinator: UICollectionViewDropCoordinator) {
        guard let mark = taker(in: list, at: coordinator.session.location(in: list)),
              let leafId = leaf(in: coordinator.session), let take = mark.drag.onDropLeaf else {
            aim(at: nil)
            drop?.collectionView(list, performDropWith: coordinator)
            return
        }
        let center = mark.convert(CGPoint(x: mark.bounds.midX, y: mark.bounds.midY), to: list)
        for item in coordinator.items {
            coordinator.drop(item.dragItem, to: UIDragPreviewTarget(
                container: list, center: center, transform: CGAffineTransform(scaleX: 0.2, y: 0.2)))
        }
        aim(at: nil)
        Haptic.success()
        take(leafId)
    }

    // ── Helpers ───────────────────────────────────────────────────────────

    /// The leaf being dragged. Not told from the session's items: a drop
    /// session holds other objects than the drag session it comes from.
    private func leaf(in session: UIDropSession) -> String? {
        session.localDragSession != nil && session.items.count == 1 ? draggedLeaf : nil
    }

    private func taker(in list: UICollectionView, at point: CGPoint) -> RowMarkView? {
        guard let indexPath = list.indexPathForItem(at: point),
              let mark = RowMarkView.first(in: list.cellForItem(at: indexPath)),
              mark.drag.onDropLeaf != nil else { return nil }
        return mark
    }

    private func aim(at mark: RowMarkView?) {
        guard mark !== target else { return }
        target = mark
        highlight.show(on: mark)
        if mark != nil { Haptic.toggle() }
    }

    private func card(for row: ListRowDrag, traits: UITraitCollection) -> UIDragPreview {
        let host = UIHostingController(rootView: DraggedRowCard(row: row))
        host.safeAreaRegions = []
        host.overrideUserInterfaceStyle = traits.userInterfaceStyle
        host.view.backgroundColor = .clear
        let size = host.sizeThatFits(in: CGSize(width: Self.widestCard, height: .greatestFiniteMagnitude))
        host.view.frame = CGRect(origin: .zero, size: size)
        host.view.layoutIfNeeded()
        cards.append(host)
        return UIDragPreview(view: host.view, parameters: Self.parameters(size: size, traits: traits))
    }

    private static func parameters(size: CGSize, traits: UITraitCollection) -> UIDragPreviewParameters {
        let parameters = UIDragPreviewParameters()
        parameters.visiblePath = UIBezierPath(
            roundedRect: CGRect(origin: .zero, size: size), cornerRadius: cornerRadius)
        parameters.backgroundColor = UIColor.tertiarySystemGroupedBackground.resolvedColor(with: traits)
        return parameters
    }
}

/// The dragged row: its icon and its name, small enough to leave the row
/// under the finger in sight.
private struct DraggedRowCard: View {
    let row: ListRowDrag

    var body: some View {
        HStack(spacing: 10) {
            if let icon = row.icon, !icon.isEmpty {
                IconView(icon: icon, textStyle: .title3)
            } else {
                Image(systemName: row.symbolWithoutIcon).font(.pinkha(.body).weight(.medium))
            }
            Group {
                if row.title.isEmpty { Text("Untitled") } else { Text(verbatim: row.title) }
            }
            .font(.pinkha(.body).weight(.semibold))
            .lineLimit(1)
        }
        .foregroundStyle(Color(uiColor: .label))
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }
}

/// The frame around the row that will take the leaf.
private final class TargetHighlight: UIView {
    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        layer.cornerRadius = 14
        layer.cornerCurve = .continuous
        layer.borderWidth = 2.5
        backgroundColor = UIColor.label.withAlphaComponent(0.14)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(on mark: RowMarkView?) {
        var ancestor = mark?.superview
        while let view = ancestor, !(view is UICollectionViewCell) { ancestor = view.superview }
        guard let cell = ancestor else { return removeFromSuperview() }
        cell.addSubview(self)
        frame = cell.bounds.insetBy(dx: 4, dy: 4)
        layer.borderColor = UIColor.label.resolvedColor(with: cell.traitCollection).cgColor
    }
}
#endif
