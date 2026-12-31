import SwiftUI
import UIKit
import PinkhaCore
import PinkhaFFI

/// Keeps a leaf's list where its reader is: opens it there, notes the place
/// when reading pauses and when the leaf goes, holds it when the text is laid
/// out again.
///
/// A view controller for its `viewWillDisappear`: SwiftUI's `onDisappear`
/// runs once the list is gone, and there is nothing left to measure.
struct ReadingPlaceHost: UIViewControllerRepresentable {
    let vm: LeafViewModel
    let session: ReadingSession?
    let glimpse: PageGlimpse?
    /// Opened at a search hit: that is where it goes, not where it was left.
    let opensElsewhere: Bool
    /// What changes the height of the text: another value lays it all out
    /// again, and the place must hold.
    let layout: ReadingLayout
    let pause: ReadingPause
    /// The leaf goes: a picture of it can still be taken.
    let onLeaving: (UICollectionView, ReadingPlaceRuler) -> Void

    func makeUIViewController(context: Context) -> ReadingPlaceController { ReadingPlaceController(host: self) }
    func updateUIViewController(_ controller: ReadingPlaceController, context: Context) { controller.update(self) }
}

struct ReadingLayout: Equatable {
    let theme: AppSettings.Theme
    let settings: LeafReaderSettings
    let textSize: DynamicTypeSize
}

/// What the leaf and its place tell each other without the view being drawn
/// again for it.
@MainActor
final class ReadingPause {
    /// The scrolling came to rest.
    fileprivate(set) var note: () -> Void = {}
    fileprivate(set) var goToTop: (_ animated: Bool) -> Void = { _ in }
    /// The list is being put somewhere. Its rows take their height
    /// meanwhile, and must take it at once: text sliding into place would be
    /// seen as the page moving.
    fileprivate(set) var isSettling = false
}

extension View {
    func stillWhileSettling(_ pause: ReadingPause) -> some View {
        transaction { if pause.isSettling { $0.animation = nil } }
    }
}

@MainActor
final class ReadingPlaceController: UIViewController {
    private var host: ReadingPlaceHost
    private weak var list: UICollectionView?
    private var watches: [NSKeyValueObservation] = []

    /// The place to open at, until the list has it.
    private var arrival: ResolvedPlaceFfi?
    private var hasArrived = false
    /// The place held through a new layout.
    private var held: ReadingPlaceFfi?
    /// While the list settles after it was put somewhere: its rows find their
    /// height, the bar and the safe area come in.
    private var settling: (place: ResolvedPlaceFfi, until: Date)? {
        didSet { host.pause.isSettling = settling != nil }
    }
    private var isPlacing = false
    private var isShown = false

    init(host: ReadingPlaceHost) {
        self.host = host
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func loadView() {
        let probe = Probe()
        probe.isUserInteractionEnabled = false
        probe.accessibilityElementsHidden = true
        probe.enteredWindow = { [weak self] in self?.arrive() }
        view = probe
    }

    private final class Probe: UIView {
        var enteredWindow: () -> Void = {}
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil { enteredWindow() }
        }
    }

    func update(_ new: ReadingPlaceHost) {
        let isLaidOutAgain = new.layout != host.layout
        host = new
        new.pause.note = { [weak self] in self?.save() }
        new.pause.goToTop = { [weak self] in self?.goToTop(animated: $0) }
        if isLaidOutAgain { hold(for: 0.6) }
    }

    private var ruler: ReadingPlaceRuler? {
        list.map { ReadingPlaceRuler(
            list: $0, blocks: host.vm.blocks, hidden: host.vm.blocks.rowsHidden(by: host.vm.foldedCallouts)) }
    }

    // MARK: - Arriving

    /// Before anything is drawn: the first picture of the leaf is the one it
    /// was left on.
    private func arrive() {
        guard !hasArrived, let session = host.session else { return }
        hasArrived = true
        let place = session.arrive(at: host.vm.leafId, isGlimpsed: host.glimpse?.isActive ?? false)
        if !host.opensElsewhere { arrival = place }
        host.pause.isSettling = arrival != nil
        host.pause.note = { [weak self] in self?.save() }
        session.noteNow = { [weak self] in self?.save() }
        findList()
    }

    /// The first moment the list is mounted and measured, and still ahead of
    /// the first frame.
    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        arrive()
        findList()
        place()
    }

    private func findList() {
        guard list == nil, let window = view.window else { return }
        var ancestor = view.superview
        while let view = ancestor, view !== window {
            if let found = Self.firstList(in: view) { return adopt(found) }
            ancestor = view.superview
        }
        // The list is mounted by the same update, a moment later.
        DispatchQueue.main.async { [weak self] in self?.findList() }
    }

    private static func firstList(in view: UIView) -> UICollectionView? {
        if let list = view as? UICollectionView { return list }
        return view.subviews.lazy.compactMap(firstList).first
    }

    private func adopt(_ list: UICollectionView) {
        self.list = list
        watches = [
            list.observe(\.contentSize) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.contentChanged() }
            },
            list.observe(\.bounds) { [weak self] list, change in
                MainActor.assumeIsolated { self?.boundsChanged(list) }
            },
        ]
        width = list.bounds.width
        place()
    }

    private func place() {
        guard let place = arrival, let ruler, ruler.isLaidOut else { return }
        arrival = nil
        settle(at: place, for: 0.8)
    }

    // MARK: - Holding it

    private var width: CGFloat = 0

    private func contentChanged() {
        if arrival != nil { return place() }
        correct()
    }

    private func boundsChanged(_ list: UICollectionView) {
        guard list.bounds.width != width else { return }
        // Turned, or another window: the text runs over other lines.
        let isFirst = width == 0
        width = list.bounds.width
        if isFirst { place() } else { hold(for: 0.6) }
    }

    /// The text is about to be laid out another way: keep the last place
    /// noted, not the one the list has once everything moved.
    private func hold(for duration: TimeInterval) {
        guard let held else { return }
        let place = ResolvedPlaceFfi(blockId: held.block?.id, character: held.block?.character, shift: held.shift)
        settle(at: place, for: duration)
    }

    private func settle(at place: ResolvedPlaceFfi, for duration: TimeInterval) {
        settling = (place, Date().addingTimeInterval(duration))
        correct()
        DispatchQueue.main.async { [weak self] in self?.correct() }
        DispatchQueue.main.asyncAfter(deadline: .now() + duration) { [weak self] in
            self?.correct()
            self?.settling = nil
            self?.note()
        }
    }

    private func correct() {
        guard !isPlacing, let settling, let ruler, let list else { return }
        // The reader has the page in hand: it is theirs.
        guard !list.isTracking, !list.isDragging, !list.isDecelerating, Date() < settling.until.addingTimeInterval(0.1) else {
            self.settling = nil
            return
        }
        isPlacing = true
        UIView.performWithoutAnimation { _ = ruler.go(to: settling.place) }
        isPlacing = false
    }

    private func goToTop(animated: Bool) {
        guard let list else { return }
        settling = nil
        list.setContentOffset(CGPoint(x: list.contentOffset.x, y: -list.adjustedContentInset.top), animated: animated)
    }

    // MARK: - Noting it

    private func note() {
        guard settling == nil, arrival == nil, let ruler, ruler.isLaidOut else { return }
        held = ruler.place()
    }

    /// Notes the place and keeps it with the card, if it is another one.
    func save() {
        guard isShown || view.window != nil, settling == nil else { return }
        let before = held
        note()
        guard host.glimpse?.isActive != true, held != before else { return }
        host.session?.save(held, in: host.vm.leafId)
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        defer { isShown = true }
        guard hasArrived, !isShown, list != nil, let place = host.session?.reappear() else { return }
        settle(at: place, for: 0.6)
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        save()
        isShown = false
        if let list, let ruler, ruler.isLaidOut { host.onLeaving(list, ruler) }
    }
}
