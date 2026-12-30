import UIKit

/// Apple Books' page curl, from UIKit's own `UIPageViewController`.
///
/// ## Why UIKit's, and not a drawn one
///
/// The author asked for the curl "whose unfolding depends on where I grab the
/// edge". In the reference recording, the fold is near vertical when the page
/// is pulled from mid-height, runs diagonally from the corner when it is
/// pulled from the top or the bottom, and the back of the page shows its own
/// text mirrored. `UIPageViewController(transitionStyle: .pageCurl)` renders
/// exactly that, driven by the finger, and is the component Books' look comes
/// from. A curl drawn by hand (Core Image's `CIPageCurlTransition`, a mesh)
/// would only approximate it.
///
/// ## Why pictures of the pages, and not the pages themselves
///
/// A page view controller turns *view controllers*. Hosting a live
/// `LeafView` in each would put two editors on screen at once, and a leaf on
/// screen is not passive: it themes the window, claims the creation context,
/// registers itself as an open tab and owns the navigation bar's toolbar. Two
/// of them fight over all four. ONT met the same problem with its `actif`
/// flag; here the ownership is wider than one flag can settle.
///
/// So there is only ever one live leaf, and the curl runs on photographs of
/// it, in an overlay that exists only while a page turns:
///
///     touch at an edge, horizontal ──► photograph the leaf on screen (A)
///                                      overlay shows A, fully opaque
///                                      the live leaf under it becomes B
///     B has rendered               ──► photograph it, give it to the page
///                                      that is uncovered or curling in
///     finger lifts, page turns     ──► remove the overlay: B is already there
///     finger lifts, page returns   ──► live leaf back to A, then remove
///
/// The overlay sits directly above the hosting view, under the navigation
/// bar, so the bar never curls with the page.
///
/// ## Where it may start
///
/// Apple documents the page view controller's recognizers as movable "to
/// change the region of the screen in which the user can navigate using
/// gestures". They are moved onto the hosting view and filtered by a proxy
/// delegate that adds `PageEdge`'s rules and forwards everything else to the
/// controller's own delegate. The tap recognizer is turned off: a tap in an
/// editor's margin must not turn the page.
@MainActor
final class PageCurlSession: NSObject, UIPageViewControllerDataSource, UIPageViewControllerDelegate {
    var actions: PageEdgeActions

    private weak var host: UIView?
    private let pages: UIPageViewController
    private let proxy = CurlGestureProxy()
    private var movedRecognizers: [UIGestureRecognizer] = []

    private let currentPage = SnapshotPage()
    private var destinationPage: SnapshotPage?
    private var forward = true
    private var isTurning = false
    private var transitionStarted = false

    init(host: UIView, actions: PageEdgeActions) {
        self.host = host
        self.actions = actions
        self.pages = UIPageViewController(
            transitionStyle: .pageCurl,
            navigationOrientation: .horizontal,
            options: [.spineLocation: NSNumber(value: UIPageViewController.SpineLocation.min.rawValue)]
        )
        super.init()

        pages.isDoubleSided = false
        pages.dataSource = self
        pages.delegate = self
        pages.setViewControllers([currentPage], direction: .forward, animated: false)

        let overlay: UIView = pages.view
        overlay.backgroundColor = .clear
        overlay.isHidden = true
        overlay.isUserInteractionEnabled = false

        proxy.session = self
        for recognizer in pages.gestureRecognizers {
            if recognizer is UITapGestureRecognizer {
                recognizer.isEnabled = false
                continue
            }
            proxy.original = recognizer.delegate
            recognizer.delegate = proxy
            recognizer.addTarget(self, action: #selector(recognizerChanged(_:)))
            host.addGestureRecognizer(recognizer)
            movedRecognizers.append(recognizer)
        }
    }

    func uninstall() {
        for recognizer in movedRecognizers {
            recognizer.view?.removeGestureRecognizer(recognizer)
        }
        movedRecognizers.removeAll()
        pages.view.removeFromSuperview()
    }

    // MARK: Gesture rules (called by the proxy)

    func accepts(_ touch: UITouch) -> Bool {
        guard let host, !isTurning, actions.isEnabled() else { return false }
        return PageEdge.accepts(touch, in: host, actions: actions)
    }

    func shouldWait(_ other: UIGestureRecognizer) -> Bool {
        guard let host else { return false }
        return PageEdge.shouldWait(other, in: host)
    }

    /// Decides the direction, prepares both pages, then lets the page view
    /// controller decide whether it can start.
    func shouldBegin(_ recognizer: UIGestureRecognizer, original: () -> Bool) -> Bool {
        guard let host, let superview = host.superview, !isTurning,
              let pan = recognizer as? UIPanGestureRecognizer
        else { return false }

        let translation = pan.translation(in: host)
        let velocity = pan.velocity(in: host)
        let dx = translation.x != 0 ? translation.x : velocity.x
        let dy = translation.x != 0 ? translation.y : velocity.y
        guard PageEdge.isHorizontal(dx: dx, dy: dy) else { return false }
        let forward = dx < 0
        let start = pan.location(in: host).x - translation.x
        guard PageEdge.turns(forward: forward, from: start, in: host, actions: actions),
              actions.hasNeighbour(forward), let photo = PageEdge.snapshot(of: host) else { return false }

        self.forward = forward
        currentPage.image = photo
        destinationPage = SnapshotPage()
        pages.setViewControllers([currentPage], direction: .forward, animated: false)

        let overlay: UIView = pages.view
        if overlay.superview !== superview {
            superview.insertSubview(overlay, aboveSubview: host)
        }
        overlay.frame = host.frame
        overlay.isHidden = false

        guard original() else {
            overlay.isHidden = true
            destinationPage = nil
            return false
        }

        isTurning = true
        transitionStarted = false
        actions.curlBegan(forward)
        photographDestination()
        watchForAStillbornCurl(recognizer)
        return true
    }

    /// Saying yes in `gestureRecognizerShouldBegin` does not make a
    /// recognizer begin: UIKit can still fail it afterwards, in favour of
    /// another one. It then sends no action at all — no `.ended`, no
    /// `.cancelled` — and the page view controller never starts a
    /// transition, so neither of the two exits above ever runs: the overlay
    /// stayed up for good, showing the leaving page over the live one, and
    /// no other turn could start. Caught on the simulator under XCUITest
    /// (issue #514): the pan reached `.failed` right after its yes, from the
    /// book view as from the Library — instrumented, not guessed.
    private func watchForAStillbornCurl(_ recognizer: UIGestureRecognizer) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self, weak recognizer] in
            guard let self, self.isTurning, !self.transitionStarted else { return }
            switch recognizer?.state {
            case .began?, .changed?: return
            default: self.finish(committed: false)
            }
        }
    }

    /// The leaf behind the overlay needs a frame or two to render; the page
    /// that shows it is filled as soon as it has, then once more for late
    /// layout (images, fonts).
    private func photographDestination() {
        for delay in [0.06, 0.2] {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let self, self.isTurning, let host = self.host else { return }
                self.destinationPage?.image = PageEdge.snapshot(of: host)
            }
        }
    }

    @objc private func recognizerChanged(_ recognizer: UIGestureRecognizer) {
        guard recognizer.state == .ended || recognizer.state == .cancelled || recognizer.state == .failed
        else { return }
        // A curl the page view controller never started has no completion
        // to wait for: without this, the overlay would stay up forever.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            guard let self, self.isTurning, !self.transitionStarted else { return }
            self.finish(committed: false)
        }
    }

    // MARK: UIPageViewControllerDataSource

    func pageViewController(
        _ pageViewController: UIPageViewController,
        viewControllerBefore viewController: UIViewController
    ) -> UIViewController? {
        guard viewController === currentPage, !forward else { return nil }
        return destinationPage
    }

    func pageViewController(
        _ pageViewController: UIPageViewController,
        viewControllerAfter viewController: UIViewController
    ) -> UIViewController? {
        guard viewController === currentPage, forward else { return nil }
        return destinationPage
    }

    // MARK: UIPageViewControllerDelegate

    func pageViewController(
        _ pageViewController: UIPageViewController,
        willTransitionTo pendingViewControllers: [UIViewController]
    ) {
        transitionStarted = true
    }

    func pageViewController(
        _ pageViewController: UIPageViewController,
        didFinishAnimating finished: Bool,
        previousViewControllers: [UIViewController],
        transitionCompleted completed: Bool
    ) {
        finish(committed: completed)
    }

    private func finish(committed: Bool) {
        guard isTurning else { return }
        actions.curlEnded(committed)
        // Turned: the live leaf under the overlay is already the new one.
        // Returned: the old one is being put back, and the overlay keeps
        // showing it until it has rendered.
        let delay = committed ? 0.0 : 0.2
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self else { return }
            self.pages.view.isHidden = true
            self.pages.setViewControllers([self.currentPage], direction: .forward, animated: false)
            self.currentPage.image = nil
            self.destinationPage = nil
            self.isTurning = false
        }
    }
}

/// One side of the curl: a photograph of a leaf, or nothing yet. While empty
/// it is transparent, so a page being uncovered shows the live leaf beneath.
private final class SnapshotPage: UIViewController {
    private let imageView = UIImageView()

    var image: UIImage? {
        get { imageView.image }
        set { imageView.image = newValue }
    }

    override func loadView() {
        imageView.contentMode = .scaleToFill
        imageView.backgroundColor = .clear
        view = imageView
    }
}

/// Adds the page turn's rules to the page view controller's recognizers and
/// forwards the rest to their own delegate, which the controller relies on.
@MainActor
private final class CurlGestureProxy: NSObject, UIGestureRecognizerDelegate {
    weak var session: PageCurlSession?
    weak var original: UIGestureRecognizerDelegate?

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard session?.accepts(touch) == true else { return false }
        return original?.gestureRecognizer?(gestureRecognizer, shouldReceive: touch) ?? true
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        guard let session else { return false }
        return session.shouldBegin(gestureRecognizer) {
            original?.gestureRecognizerShouldBegin?(gestureRecognizer) ?? true
        }
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        original?.gestureRecognizer?(gestureRecognizer, shouldRecognizeSimultaneouslyWith: otherGestureRecognizer)
            ?? false
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRequireFailureOf otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        original?.gestureRecognizer?(gestureRecognizer, shouldRequireFailureOf: otherGestureRecognizer)
            ?? false
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldBeRequiredToFailBy otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        if session?.shouldWait(otherGestureRecognizer) == true { return true }
        return original?.gestureRecognizer?(gestureRecognizer, shouldBeRequiredToFailBy: otherGestureRecognizer)
            ?? false
    }
}
