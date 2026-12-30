import SwiftUI
import UIKit
import UIKit.UIGestureRecognizerSubclass
import PinkhaCore

// MARK: - Where a page turn may start

/// A view near the edge whose own horizontal drag is never a page turn.
protocol OwnsHorizontalDrag: UIView {}

/// The page turn starts from the edges of the screen, and only there.
///
/// A leaf is an editor. In its middle, a horizontal drag already means
/// something: on a block row it reveals Indent (rightwards) or Outdent and
/// Delete (leftwards), and inside a text view it extends a selection. ONT's
/// reader can take a swipe anywhere because its page is read-only; ours
/// cannot without stealing those gestures.
///
/// Starting "only when no text view is first responder" would not be enough:
/// the row swipe actions work without the keyboard. The edges, on the other
/// hand, are the rows' side insets — no glyph lives there — so a band of that
/// width collides with nothing a reader aims at. Within the band, touches that
/// land on a text view (a selection handle hanging over the margin) or on a
/// list in edit mode (the reorder handles sit at the trailing edge) are left
/// alone.
///
/// The left edge is also where the system's back swipe starts, and there is
/// one rule for both: it turns back to the previous page while there is one,
/// and leaves the book on the first. A right swipe that starts further in is
/// never a page turn: it always goes back.
enum PageEdge {
    /// The width of each band. The block rows are inset 20 pt; the extra
    /// points only reach a text view, which `accepts` turns down anyway.
    static let band: CGFloat = 24

    @MainActor
    static func accepts(_ touch: UITouch, in host: UIView, hasPreviousPage: Bool) -> Bool {
        let x = touch.location(in: host).x
        guard (x <= band && hasPreviousPage) || x >= host.bounds.width - band else { return false }
        var view = touch.view
        while let current = view, current !== host {
            if current is UITextView || current is UITextField || current is OwnsHorizontalDrag { return false }
            // A wide table in the page: the drag reveals its other columns.
            if let scroll = current as? UIScrollView, scroll.contentSize.width > scroll.bounds.width + 1 {
                return false
            }
            if let collection = current as? UICollectionView, collection.isEditing { return false }
            if let table = current as? UITableView, table.isEditing { return false }
            view = current.superview
        }
        return true
    }

    /// ONT's axis rule: a gesture is horizontal when its horizontal travel
    /// beats the vertical one by half again, and it is judged once.
    static func isHorizontal(dx: CGFloat, dy: CGFloat) -> Bool {
        abs(dx) > abs(dy) * 1.5
    }

    /// Our recognizer makes the leaf's own recognizers wait for it to fail —
    /// the row swipe actions above all — except the list's scroll pan, which
    /// already declines horizontal drags by itself and must keep scrolling at
    /// once when a vertical drag starts in the band.
    @MainActor
    static func shouldWait(_ other: UIGestureRecognizer, in host: UIView) -> Bool {
        guard let view = other.view, view.isDescendant(of: host) else { return false }
        return !(other is UIPanGestureRecognizer && view is UIScrollView)
    }

    @MainActor
    static func snapshot(of view: UIView) -> UIImage? {
        guard view.window != nil, view.bounds.width > 0, view.bounds.height > 0 else { return nil }
        let format = UIGraphicsImageRendererFormat()
        format.scale = view.traitCollection.displayScale
        format.opaque = true
        return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in
            view.drawHierarchy(in: view.bounds, afterScreenUpdates: false)
        }
    }
}

// MARK: - The slide's recognizer

/// A pan that begins only once it has travelled 20 points horizontally.
///
/// It reproduces ONT's `DragGesture(minimumDistance: 20)` and its axis rule,
/// decided once at that distance and never revisited — ONT : « Un geste a un
/// axe, il ne change pas d'avis en route. » — but in UIKit, so it can be told
/// to start only from the edges and to make the row swipe actions wait.
///
/// ONT already drives the same state machine from a second source (the Mac's
/// two-finger scroll), "sans qu'une ligne change" : the slide's logic lives in
/// `LeafPager` and this recognizer only feeds it.
final class EdgeSlideRecognizer: UIGestureRecognizer {
    static let minimumDistance: CGFloat = 20

    private(set) var translation: CGSize = .zero
    /// Where a flick would carry the page, à la `predictedEndTranslation`.
    private(set) var predictedTranslationX: CGFloat = 0

    private var start: CGPoint = .zero
    private var samples: [(x: CGFloat, time: TimeInterval)] = []

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        guard (event.allTouches?.count ?? touches.count) == 1, let touch = touches.first, let view else {
            state = .failed
            return
        }
        start = touch.location(in: view)
        samples = [(start.x, touch.timestamp)]
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let touch = touches.first, let view else { return }
        if (event.allTouches?.count ?? 1) > 1 {
            state = (state == .possible) ? .failed : .cancelled
            return
        }
        let point = touch.location(in: view)
        translation = CGSize(width: point.x - start.x, height: point.y - start.y)
        samples.append((point.x, touch.timestamp))
        if samples.count > 6 { samples.removeFirst(samples.count - 6) }

        switch state {
        case .possible:
            guard hypot(translation.width, translation.height) >= Self.minimumDistance else { return }
            state = PageEdge.isHorizontal(dx: translation.width, dy: translation.height) ? .began : .failed
        case .began, .changed:
            state = .changed
        default:
            break
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        guard state == .began || state == .changed else {
            state = .failed
            return
        }
        predictedTranslationX = translation.width + Self.projection(of: velocityX)
        state = .ended
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        state = (state == .began || state == .changed) ? .cancelled : .failed
    }

    override func reset() {
        super.reset()
        translation = .zero
        predictedTranslationX = 0
        samples.removeAll()
    }

    /// Points per second over the last ~100 ms of samples.
    private var velocityX: CGFloat {
        guard let last = samples.last,
              let first = samples.first(where: { last.time - $0.time <= 0.1 }),
              last.time > first.time
        else { return 0 }
        return (last.x - first.x) / CGFloat(last.time - first.time)
    }

    /// Distance a scroll view decelerating at the normal rate would still
    /// travel — the projection SwiftUI's predicted translation is built on.
    nonisolated static func projection(of velocity: CGFloat) -> CGFloat {
        let rate = UIScrollView.DecelerationRate.normal.rawValue
        return velocity / 1000 * rate / (1 - rate)
    }
}

// MARK: - The bridge between the pager and UIKit

/// What `LeafPager` lets the gesture do, refreshed at every render.
@MainActor
struct PageEdgeActions {
    var isEnabled: () -> Bool = { false }
    var hasNeighbour: (_ forward: Bool) -> Bool = { _ in false }
    var slideChanged: (_ dx: CGFloat) -> Void = { _ in }
    var slideEnded: (_ dx: CGFloat, _ predictedDx: CGFloat) -> Void = { _, _ in }
    var curlBegan: (_ forward: Bool) -> Void = { _ in }
    var curlEnded: (_ committed: Bool) -> Void = { _ in }
}

/// A handle the pager keeps on the UIKit view that hosts it, to photograph it.
@MainActor
final class PageEdgeLink {
    weak var host: UIView?

    func snapshot() -> UIImage? {
        host.flatMap(PageEdge.snapshot(of:))
    }
}

/// Installs the page turn's gesture on the view that hosts the leaf.
///
/// The gesture cannot live on a SwiftUI view laid over the leaf: whatever is
/// on top receives the touch, and the list underneath would stop scrolling in
/// the bands. Attached to the hosting view — an ancestor of the list — it sees
/// every touch alongside the list's own recognizers and declines all but the
/// ones that start at an edge.
struct PageEdgeGestureHost: UIViewRepresentable {
    let style: BookPageTurn
    let actions: PageEdgeActions
    let link: PageEdgeLink

    func makeCoordinator() -> PageEdgeCoordinator { PageEdgeCoordinator() }

    func makeUIView(context: Context) -> MarkerView {
        let marker = MarkerView()
        marker.coordinator = context.coordinator
        context.coordinator.update(style: style, actions: actions, link: link)
        return marker
    }

    func updateUIView(_ marker: MarkerView, context: Context) {
        context.coordinator.update(style: style, actions: actions, link: link)
    }

    static func dismantleUIView(_ marker: MarkerView, coordinator: PageEdgeCoordinator) {
        coordinator.detach()
    }

    /// Zero-sized; only here to find its way to the hosting view.
    final class MarkerView: UIView {
        weak var coordinator: PageEdgeCoordinator?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            backgroundColor = .clear
        }

        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil {
                coordinator?.detach()
            } else {
                coordinator?.attach(from: self)
            }
        }
    }
}

@MainActor
final class PageEdgeCoordinator: NSObject, UIGestureRecognizerDelegate {
    private var style: BookPageTurn = .slide
    private var actions = PageEdgeActions()
    private weak var link: PageEdgeLink?
    private weak var host: UIView?
    private var slideRecognizer: EdgeSlideRecognizer?
    private var curl: PageCurlSession?

    func update(style: BookPageTurn, actions: PageEdgeActions, link: PageEdgeLink) {
        self.actions = actions
        self.link = link
        link.host = host
        curl?.actions = actions
        if style != self.style {
            self.style = style
            install()
        }
    }

    func attach(from marker: UIView) {
        // The nearest view controller up the responder chain is the hosting
        // controller of the navigation destination; its view contains both
        // the leaf's list and the marker.
        var responder: UIResponder? = marker
        while let current = responder, !(current is UIViewController) {
            responder = current.next
        }
        guard let host = (responder as? UIViewController)?.view else { return }
        if host === self.host { return }
        detach()
        self.host = host
        link?.host = host
        install()
    }

    func detach() {
        uninstall()
        host = nil
        link?.host = nil
    }

    private func install() {
        uninstall()
        guard let host else { return }
        switch style {
        case .slide:
            let recognizer = EdgeSlideRecognizer(target: self, action: #selector(handleSlide(_:)))
            recognizer.delegate = self
            recognizer.cancelsTouchesInView = true
            host.addGestureRecognizer(recognizer)
            slideRecognizer = recognizer
        case .curl:
            let session = PageCurlSession(host: host, actions: actions)
            curl = session
        }
    }

    private func uninstall() {
        if let slideRecognizer {
            slideRecognizer.view?.removeGestureRecognizer(slideRecognizer)
        }
        slideRecognizer = nil
        curl?.uninstall()
        curl = nil
    }

    @objc private func handleSlide(_ recognizer: EdgeSlideRecognizer) {
        switch recognizer.state {
        case .began, .changed:
            actions.slideChanged(recognizer.translation.width)
        case .ended:
            actions.slideEnded(recognizer.translation.width, recognizer.predictedTranslationX)
        case .cancelled, .failed:
            // Taken away mid-course (a call, a second finger): the page goes
            // back, as for any gesture that did not go far enough.
            actions.slideEnded(0, 0)
        default:
            break
        }
    }

    // MARK: UIGestureRecognizerDelegate

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard let host, actions.isEnabled() else { return false }
        return PageEdge.accepts(touch, in: host, hasPreviousPage: actions.hasNeighbour(false))
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldBeRequiredToFailBy otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        guard let host else { return false }
        return PageEdge.shouldWait(otherGestureRecognizer, in: host)
    }
}

// MARK: - The system's back swipe

/// Turns off the navigation controller's edge swipe while the leaf on screen
/// has a previous page (see `PageEdge`), and gives it back on the way out.
///
/// Ported from ONT (`sansGesteDeRetourSysteme`). ONT : « Le glissement de
/// retour du système part du bord gauche et pousse vers la droite —
/// exactement le geste qui demande l'unité précédente. Deux commandes sur un
/// même mouvement, et c'est le système qui gagne : on croyait feuilleter, on
/// quittait la lecture. » The back button stays.
struct SystemBackSwipeDisabler: UIViewControllerRepresentable {
    let active: Bool

    func makeUIViewController(context: Context) -> Disabler { Disabler() }

    func updateUIViewController(_ disabler: Disabler, context: Context) {
        disabler.active = active
    }

    final class Disabler: UIViewController {
        private var isOnScreen = false

        var active = false {
            didSet { if isOnScreen { apply() } }
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            isOnScreen = true
            apply()
        }

        /// Given back on disappearance, not only cut on appearance: the
        /// gesture belongs to the whole stack. ONT : « Oublier de le rendre le
        /// supprimerait partout ailleurs dans l'app, et le défaut ne se
        /// verrait que trois écrans plus loin. »
        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            isOnScreen = false
            navigationController?.interactivePopGestureRecognizer?.isEnabled = true
        }

        private func apply() {
            navigationController?.interactivePopGestureRecognizer?.isEnabled = !active
        }
    }
}
