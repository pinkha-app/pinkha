#if canImport(UIKit)
import PinkhaCore
import SwiftUI
import UIKit

/// The leaf being dragged. It outlives the page it was lifted from: another
/// finger, or staying over a shelf, may change the page during the drag.
@Observable @MainActor
final class LeafDrag {
    static let shared = LeafDrag()

    private(set) var leafId: String?
    /// Kept until the end: it tells UIKit's side of the drag.
    @ObservationIgnored private(set) var list: UICollectionView?
    /// Where the finger was when a page came under it, in the window.
    @ObservationIgnored private var arrival: CGPoint?

    private static let settledFinger: CGFloat = 14

    func begin(_ leafId: String, from list: UICollectionView) {
        self.leafId = leafId
        self.list = list
        arrival = nil
    }

    func end() {
        // Read by views: only a change is written.
        if leafId != nil { leafId = nil }
        list = nil
        arrival = nil
    }

    /// Not told from the session's items: a drop session holds other objects
    /// than the drag session it comes from.
    func leaf(in session: UIDropSession) -> String? {
        session.localDragSession != nil && session.items.count == 1 ? leafId : nil
    }

    func arrived(at point: CGPoint, in view: UIView) { arrival = view.convert(point, to: nil) }

    /// What comes under a still finger waits for it to move: pages would
    /// otherwise open one after the other.
    func hasMoved(to point: CGPoint, in view: UIView) -> Bool {
        guard let arrival else { return true }
        let finger = view.convert(point, to: nil)
        guard hypot(finger.x - arrival.x, finger.y - arrival.y) > Self.settledFinger else { return false }
        self.arrival = nil
        return true
    }
}

/// Opens what the finger stays over, as the system does.
@MainActor
final class SpringLoad {
    private static let delay = Duration.milliseconds(700)
    private static let blink = Duration.milliseconds(110)

    private var task: Task<Void, Never>?

    func start(blink: @escaping @MainActor (Bool) -> Void, open: @escaping @MainActor () -> Void) {
        task?.cancel()
        task = Task {
            try? await Task.sleep(for: Self.delay)
            for isShown in [false, true, false, true] {
                guard !Task.isCancelled else { return }
                blink(isShown)
                try? await Task.sleep(for: Self.blink)
            }
            guard !Task.isCancelled, LeafDrag.shared.leafId != nil else { return }
            Haptic.toggle()
            open()
        }
    }

    func cancel() {
        task?.cancel()
        task = nil
    }
}

extension View {
    /// While a leaf is dragged, a place at the bottom of the page that takes
    /// it out.
    /// - Parameter onSpringLoad: leaves the page, the leaf still held.
    public func leafExit(
        _ title: LocalizedStringKey, onDrop: @escaping @MainActor (String) -> Void,
        onSpringLoad: (@MainActor () -> Void)?
    ) -> some View {
        overlay(alignment: .bottom) { LeafExit(title: title, onDrop: onDrop, onSpringLoad: onSpringLoad) }
    }
}

private struct LeafExit: View {
    let title: LocalizedStringKey
    let onDrop: @MainActor (String) -> Void
    let onSpringLoad: (@MainActor () -> Void)?

    @State private var isAimedAt = false
    @State private var isLit = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var isShown: Bool { LeafDrag.shared.leafId != nil }

    var body: some View {
        ZStack {
            if isShown {
                Label(title, systemImage: "arrow.up.backward")
                    .font(.pinkha(.body).weight(.semibold))
                    .foregroundStyle(Color(uiColor: .label))
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 14)
                    .frame(maxWidth: 520, minHeight: 76)
                    .frame(maxWidth: .infinity)
                    .background(Color(uiColor: .tertiarySystemGroupedBackground), in: shape)
                    .overlay {
                        shape.strokeBorder(
                            Color(uiColor: isAimedAt ? .label : .separator), lineWidth: isAimedAt ? 2.5 : 1)
                            .opacity(isLit ? 1 : 0.15)
                    }
                    .shadow(color: .black.opacity(0.25), radius: 12, y: 4)
                    .overlay {
                        LeafDropArea(onDrop: onDrop, onSpringLoad: onSpringLoad, isAimedAt: $isAimedAt, isLit: $isLit)
                    }
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.snappy(duration: 0.3), value: isShown)
    }

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: 26, style: .continuous) }
}

/// Through UIKit: the item of a list's reordering carries no type that
/// SwiftUI's drop modifiers could name.
private struct LeafDropArea: UIViewRepresentable {
    let onDrop: @MainActor (String) -> Void
    let onSpringLoad: (@MainActor () -> Void)?
    @Binding var isAimedAt: Bool
    @Binding var isLit: Bool

    func makeCoordinator() -> Coordinator { Coordinator(area: self) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.addInteraction(UIDropInteraction(delegate: context.coordinator))
        return view
    }

    func updateUIView(_ view: UIView, context: Context) { context.coordinator.area = self }

    static func dismantleUIView(_ view: UIView, coordinator: Coordinator) { coordinator.springLoad.cancel() }

    @MainActor
    final class Coordinator: NSObject, UIDropInteractionDelegate {
        var area: LeafDropArea
        let springLoad = SpringLoad()
        private var isLoading = false

        init(area: LeafDropArea) { self.area = area }

        func dropInteraction(_ interaction: UIDropInteraction, canHandle session: UIDropSession) -> Bool {
            LeafDrag.shared.leaf(in: session) != nil
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnter session: UIDropSession) {
            interaction.view.map { LeafDrag.shared.arrived(at: session.location(in: $0), in: $0) }
            area.isAimedAt = true
            Haptic.tap()
        }

        func dropInteraction(
            _ interaction: UIDropInteraction, sessionDidUpdate session: UIDropSession
        ) -> UIDropProposal {
            if let view = interaction.view, let open = area.onSpringLoad, !isLoading,
               LeafDrag.shared.hasMoved(to: session.location(in: view), in: view) {
                isLoading = true
                springLoad.start(blink: { [weak self] in self?.area.isLit = $0 }, open: open)
            }
            return UIDropProposal(operation: .move)
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidExit session: UIDropSession) { rest() }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnd session: UIDropSession) {
            rest()
            LeafDrag.shared.end()
        }

        func dropInteraction(_ interaction: UIDropInteraction, performDrop session: UIDropSession) {
            guard let leafId = LeafDrag.shared.leaf(in: session) else { return }
            rest()
            Haptic.success()
            area.onDrop(leafId)
        }

        func dropInteraction(
            _ interaction: UIDropInteraction, previewForDropping item: UIDragItem,
            withDefault preview: UITargetedDragPreview
        ) -> UITargetedDragPreview? {
            guard let view = interaction.view, view.window != nil else { return preview }
            return preview.retargetedPreview(with: UIDragPreviewTarget(
                container: view, center: CGPoint(x: view.bounds.midX, y: view.bounds.midY),
                transform: CGAffineTransform(scaleX: 0.2, y: 0.2)))
        }

        private func rest() {
            springLoad.cancel()
            isLoading = false
            area.isAimedAt = false
            area.isLit = true
        }
    }
}
#endif
