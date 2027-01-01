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
    private(set) var onSpringLoad: (@MainActor () -> Void)?

    /// - Parameters:
    ///   - leafId: set when the row is a leaf, which a shelf can take.
    ///   - onDropLeaf: set when the row takes leaves.
    ///   - onSpringLoad: opens the row when a leaf stays over it.
    public init(
        leafId: String? = nil, icon: String?, symbolWithoutIcon: String, title: String,
        onDropLeaf: (@MainActor (String) -> Void)? = nil, onSpringLoad: (@MainActor () -> Void)? = nil
    ) {
        self.leafId = leafId
        self.icon = icon
        self.symbolWithoutIcon = symbolWithoutIcon
        self.title = title
        self.onDropLeaf = onDropLeaf
        self.onSpringLoad = onSpringLoad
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

    /// Lets a leaf dragged from another list be dropped anywhere in this one.
    public func listTakesLeaves(_ take: @escaping @MainActor (String) -> Void) -> some View {
        background(ListMark(take: take).accessibilityHidden(true))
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

private struct ListMark: UIViewRepresentable {
    let take: @MainActor (String) -> Void

    func makeUIView(context: Context) -> ListMarkView { ListMarkView(take: take) }
    func updateUIView(_ view: ListMarkView, context: Context) {
        view.take = take
        view.joinList()
        // The list may be put on the page after what lies behind it.
        Task { view.joinList() }
    }
}

/// A view that makes its list's drag and drop ours.
private class ListMemberView: UIView {
    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        joinList()
    }

    final func joinList() {
        guard window != nil, let list else { return }
        joined(ListDragCoordinator.attached(to: list))
    }

    var list: UICollectionView? {
        var ancestor = superview
        while let view = ancestor, !(view is UICollectionView) { ancestor = view.superview }
        return ancestor as? UICollectionView
    }

    func joined(_ coordinator: ListDragCoordinator) {}
}

/// Behind a list, on the same page.
private final class ListMarkView: ListMemberView {
    var take: @MainActor (String) -> Void

    init(take: @escaping @MainActor (String) -> Void) {
        self.take = take
        super.init()
    }

    /// The outermost list of the page: a row may hold a list of its own.
    override var list: UICollectionView? {
        var responder: UIResponder? = self
        while let current = responder, !(current is UIViewController) { responder = current.next }
        var level = (responder as? UIViewController).map { [$0.view as UIView] } ?? []
        while !level.isEmpty {
            if let list = level.lazy.compactMap({ $0 as? UICollectionView }).first { return list }
            level = level.flatMap(\.subviews)
        }
        return nil
    }

    override func joined(_ coordinator: ListDragCoordinator) { coordinator.takeFromElsewhere = take }
}

/// Tells the list's drag and drop which row a cell holds.
private final class RowMarkView: ListMemberView {
    var drag: ListRowDrag

    init(drag: ListRowDrag) {
        self.drag = drag
        super.init()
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

    /// What to do with a leaf dropped here and dragged from another list.
    var takeFromElsewhere: (@MainActor (String) -> Void)?

    private var heldRow: ListRowDrag?
    /// A hosted view does not keep its controller.
    private var cards: [UIViewController] = []
    private weak var target: RowMarkView?
    private let highlight = TargetHighlight()
    private let springLoad = SpringLoad()

    static func attached(to list: UICollectionView) -> ListDragCoordinator {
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
        return coordinator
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
        LeafDrag.shared.end()
        cards = []
        // Several rows at once: which item is which row is not known.
        if session.items.count == 1, let item = session.items.first, let row = heldRow {
            if let leafId = row.leafId { LeafDrag.shared.begin(leafId, from: list) }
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
        LeafDrag.shared.end()
        cards = []
        drag?.collectionView?(list, dragSessionDidEnd: session)
    }

    // ── Drop ──────────────────────────────────────────────────────────────

    func collectionView(_ list: UICollectionView, dropSessionDidEnter session: UIDropSession) {
        LeafDrag.shared.arrived(at: session.location(in: list), in: list)
        drop?.collectionView?(list, dropSessionDidEnter: session)
    }

    /// Also told here: the list the leaf left may be gone by now.
    func collectionView(_ list: UICollectionView, dropSessionDidEnd session: UIDropSession) {
        aim(at: nil)
        LeafDrag.shared.end()
        drop?.collectionView?(list, dropSessionDidEnd: session)
    }

    func collectionView(
        _ list: UICollectionView, dropSessionDidUpdate session: UIDropSession,
        withDestinationIndexPath destination: IndexPath?
    ) -> UICollectionViewDropProposal {
        if leaf(in: session) != nil, let mark = taker(in: list, at: session.location(in: list)) {
            aim(at: mark)
            return UICollectionViewDropProposal(operation: .move, intent: .unspecified)
        }
        aim(at: nil)
        if leafFromElsewhere(in: session, list: list) != nil {
            highlight.show(around: list)
            return UICollectionViewDropProposal(operation: .move, intent: .unspecified)
        }
        return drop?.collectionView?(list, dropSessionDidUpdate: session, withDestinationIndexPath: destination)
            ?? UICollectionViewDropProposal(operation: .cancel)
    }

    func collectionView(_ list: UICollectionView, dropSessionDidExit session: UIDropSession) {
        aim(at: nil)
        drop?.collectionView?(list, dropSessionDidExit: session)
    }

    func collectionView(_ list: UICollectionView, performDropWith coordinator: UICollectionViewDropCoordinator) {
        let session = coordinator.session
        let point = session.location(in: list)
        let mark = taker(in: list, at: point)
        aim(at: nil)
        highlight.removeFromSuperview()
        if let mark, let leafId = leaf(in: session), let take = mark.drag.onDropLeaf {
            let center = mark.convert(CGPoint(x: mark.bounds.midX, y: mark.bounds.midY), to: list)
            land(coordinator, in: list, at: center)
            take(leafId)
        } else if let leafId = leafFromElsewhere(in: session, list: list), let takeFromElsewhere {
            land(coordinator, in: list, at: point)
            takeFromElsewhere(leafId)
        } else {
            drop?.collectionView(list, performDropWith: coordinator)
        }
    }

    private func land(_ coordinator: UICollectionViewDropCoordinator, in list: UICollectionView, at center: CGPoint) {
        for item in coordinator.items {
            coordinator.drop(item.dragItem, to: UIDragPreviewTarget(
                container: list, center: center, transform: CGAffineTransform(scaleX: 0.2, y: 0.2)))
        }
        Haptic.success()
    }

    // ── Helpers ───────────────────────────────────────────────────────────

    private func leaf(in session: UIDropSession) -> String? { LeafDrag.shared.leaf(in: session) }

    private func leafFromElsewhere(in session: UIDropSession, list: UICollectionView) -> String? {
        takeFromElsewhere != nil && LeafDrag.shared.list !== list ? leaf(in: session) : nil
    }

    private func taker(in list: UICollectionView, at point: CGPoint) -> RowMarkView? {
        guard LeafDrag.shared.hasMoved(to: point, in: list) else { return nil }
        guard let indexPath = list.indexPathForItem(at: point),
              let mark = RowMarkView.first(in: list.cellForItem(at: indexPath)),
              mark.drag.onDropLeaf != nil else { return nil }
        return mark
    }

    private func aim(at mark: RowMarkView?) {
        guard mark !== target || mark == nil else { return }
        springLoad.cancel()
        target = mark
        highlight.show(on: mark)
        guard let mark else { return }
        Haptic.tap()
        guard mark.drag.onSpringLoad != nil else { return }
        springLoad.start(
            blink: { [highlight] in highlight.alpha = $0 ? 1 : 0.15 },
            open: { [weak self, weak mark] in
                guard let self, let mark, mark === target else { return }
                aim(at: nil)
                mark.drag.onSpringLoad?()
            })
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

/// The frame around what will take the leaf: a row, or the whole list.
private final class TargetHighlight: UIView {
    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        layer.cornerRadius = 14
        layer.cornerCurve = .continuous
        layer.borderWidth = 2.5
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(on mark: RowMarkView?) {
        var ancestor = mark?.superview
        while let view = ancestor, !(view is UICollectionViewCell) { ancestor = view.superview }
        alpha = 1
        guard let cell = ancestor else { return removeFromSuperview() }
        backgroundColor = UIColor.label.withAlphaComponent(0.14)
        cell.addSubview(self)
        frame = cell.bounds.insetBy(dx: 4, dy: 4)
        layer.borderColor = UIColor.label.resolvedColor(with: cell.traitCollection).cgColor
    }

    /// Beside the list, not inside: it does not scroll with the rows.
    func show(around list: UICollectionView) {
        guard let host = list.superview else { return }
        alpha = 1
        if superview !== host { host.addSubview(self) }
        backgroundColor = .clear
        frame = list.frame.inset(by: list.adjustedContentInset).insetBy(dx: 5, dy: 0)
        layer.borderColor = UIColor.label.resolvedColor(with: list.traitCollection).cgColor
    }
}
#endif
