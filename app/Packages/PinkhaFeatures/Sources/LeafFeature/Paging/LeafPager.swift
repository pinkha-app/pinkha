import SwiftUI
import UIKit
import PinkhaCore
import PinkhaFFI

/// A leaf of a book, which turns to the previous or next leaf of that book.
///
/// Mounted by `OpenedLeaf` — the one way the app opens a leaf — whenever the
/// leaf is bound to a book, whatever it was opened from. A leaf no book binds
/// is opened as a bare `LeafView` and does not page at all. Past the last leaf
/// of the book, or before its first, the turn crosses into the linked book
/// (`LeafPagePosition`).
///
/// ## One live leaf, always
///
/// ONT keeps the outgoing and the arriving chapter side by side for the length
/// of the transition. A Pinkha leaf cannot be doubled that way: `LeafView`
/// themes the window, claims the creation context, marks itself as an open
/// tab and owns the toolbar on appearance, and undoes some of that on
/// disappearance. Two of them on screen would fight over all of it.
///
/// So the swap is done in two steps — the old leaf leaves, then the new one
/// arrives — with a photograph of the old one bridging the gap:
///
///     turn ──► photograph A, show it, unmount A    (A flushes and lets go)
///          ──► next run-loop turn: mount B         (B takes over)
///
/// Doing it in one step would let SwiftUI run B's `onAppear` before A's
/// `onDisappear`, and A would hand the window back to the app's appearance
/// right after B had themed it.
///
/// ## The cost hidden in the gesture
///
/// ONT : « L'unité qui arrive est construite au moment où le geste franchit
/// le seuil — pendant que le doigt est encore posé, et que le texte courant
/// occupe toujours l'écran. Le temps de construction se dépense donc là où il
/// ne se voit pas. » A leaf's expensive part is its view model — the FFI read
/// and the decode of every block — so that is what is built at the threshold,
/// through `TabManager`, whose cache then hands the very same model to the
/// arriving `LeafView`.
public struct LeafPager: View {
    @Environment(TabManager.self) private var tabManager
    @Environment(AppSettings.self) private var settings
    @Environment(ReaderMode.self) private var readerMode
    @Environment(\.layoutDirection) private var outerLayoutDirection
    @Environment(\.readingSession) private var readingSession

    /// The pages of the book the leaf was opened in. Past its ends the
    /// reader may be in another book: ask `position`, not this.
    private let openedOrder: LeafPageOrder
    private let onDisappear: (() -> Void)?

    /// Where the reader is — the place neighbours are counted from.
    @State private var position: LeafPagePosition
    /// The leaf mounted on screen; `nil` during the one run-loop turn between
    /// two leaves.
    @State private var live: LeafViewModel?
    /// The leaf waiting to be mounted, and what to do once it is.
    @State private var pending: LeafViewModel?
    @State private var pendingArrival: Arrival = .none
    /// The photograph standing in for the leaf that just left.
    @State private var bridge: UIImage?
    /// Where a cancelled curl takes the reader back to.
    @State private var curlOrigin: (leaf: LeafViewModel, position: LeafPagePosition)?
    /// The search hit to reveal in the first leaf; dropped at the first turn,
    /// so coming back to that leaf does not jump to it again.
    @State private var scrollTarget: String?

    // The slide's state — ONT's names, in English.

    /// The arriving leaf, built as soon as the threshold is crossed (ONT's
    /// `entrant`).
    @State private var incoming: LeafViewModel?
    /// How far the finger has moved the page (`glisse`).
    @State private var slide: CGFloat = 0
    /// −1 towards the next leaf, +1 towards the previous one (`sens`).
    @State private var direction: CGFloat = 0
    @State private var inTransition = false
    /// ONT's `voile`. There it keeps the prebuilt arriving chapter invisible;
    /// here the arriving leaf is never mounted early, so it only fades the
    /// label, exactly as it does in ONT.
    @State private var veil: Double = 1
    /// True as soon as the horizontal gesture has taken over (`gesteEngage`).
    @State private var gestureEngaged = false
    /// True once the threshold is crossed: letting go now turns the page
    /// (`arme`).
    @State private var armed = false
    /// A counter, not a flag: two cancellations in a row must be felt twice.
    @State private var cancellations = 0
    /// Same reason; one per page actually turned, whatever the animation.
    @State private var arrivals = 0
    /// The fold's depth (`creux`) — a state, not a computation: it must be
    /// able to reset independently of the finger.
    @State private var bite: CGFloat = 0
    @State private var size: CGSize = .zero
    @State private var surface: LeafPageSurface = .fallback
    @State private var link = PageEdgeLink()
    /// True while a curl shows a leaf the reader has not turned to yet.
    @State private var glimpse = PageGlimpse()

    public init(
        startVM: LeafViewModel,
        order: LeafPageOrder?,
        onDisappear: (() -> Void)? = nil,
        scrollToBlockId: String? = nil
    ) {
        self.openedOrder = order ?? .empty
        self.onDisappear = onDisappear
        _position = State(initialValue: LeafPagePosition(leafId: startVM.leafId))
        _live = State(initialValue: startVM)
        _scrollTarget = State(initialValue: scrollToBlockId)
    }

    private enum Arrival {
        case none
        /// The slide's arrival: the leaf appears this far off its place.
        case slide(entryOffset: CGFloat)
        /// Behind the curl's overlay: nothing to animate.
        case still
    }

    private var pagingActive: Bool { position.canPage(openedIn: openedOrder) }

    private func neighbour(forward: Bool) -> LeafPageStop? {
        position.neighbour(forward: forward, openedIn: openedOrder)
    }

    private var pageMargin: CGFloat {
        // Same inset as the block rows (`LeafView+BlockCallbacks`).
        let settings = (live ?? pending)?.readerSettings
        return ReaderTypographyOverrides.pageMargin(
            marginScale: settings?.marginScale ?? 0,
            customLayoutEnabled: settings?.customLayoutEnabled ?? false)
    }

    private var threshold: CGFloat {
        PageSlideGeometry.threshold(width: size.width, pageMargin: pageMargin)
    }

    private var density: Double {
        PageSlideGeometry.density(
            armed: armed, progress: PageSlideGeometry.progress(slide: slide, threshold: threshold))
    }

    public var body: some View {
        // No `GeometryReader` around the page — ONT : « Enveloppant, il
        // respecte la zone sûre et enferme tout ce qu'il porte sous la barre
        // de navigation. » The size is read without wrapping anything.
        ZStack {
            // The paper, always there: it is what shows in the bite, never
            // the next leaf.
            surface.paper
                .ignoresSafeArea()

            Group {
                if let live {
                    LeafView(vm: live, onDisappear: nil, scrollToBlockId: scrollTarget, glimpse: glimpse)
                        .id(live.leafId)
                        .environment(\.layoutDirection, outerLayoutDirection)
                        // A lifted page does not scroll. ONT : « on tournait
                        // la page en descendant d'un demi-écran sans l'avoir
                        // voulu. »
                        .scrollDisabled(gestureEngaged || inTransition)
                } else {
                    Color.clear.onAppear(perform: mountPending)
                }
            }
            .offset(x: slide)

            if let bridge {
                Image(uiImage: bridge)
                    .resizable()
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
            }

            // The bite. ONT clips its page with the bitten outline and lets
            // the paper beneath show through. The same region painted with
            // the paper gives the same picture without a mask: a mask on a
            // scrolling editor would cost an offscreen pass on every frame
            // of every scroll, gesture or not.
            PageUncovered(pageEdge: direction < 0 ? size.width : 0, bite: bite, onRight: direction < 0)
                .fill(surface.paper)
                .allowsHitTesting(false)
                .opacity(bite == 0 ? 0 : 1)

            PageUncovered(pageEdge: direction < 0 ? size.width : 0, bite: bite, onRight: direction < 0)
                .fill(
                    LinearGradient(
                        stops: PageTurnShade.stops,
                        startPoint: direction < 0 ? .leading : .trailing,
                        endPoint: direction < 0 ? .trailing : .leading
                    )
                )
                .allowsHitTesting(false)
                // Density goes through opacity, not the stops: an opacity
                // interpolates, a list of stops does not.
                .opacity(bite == 0 ? 0 : density)

            // The title, in the belly — at the height where the page gives.
            if bite > 1, let next = neighbour(forward: direction < 0) {
                PageTurnLabel(stop: next, ink: surface.ink, density: density)
                    .position(
                        x: (direction < 0 ? size.width : 0) + direction * bite * 0.5,
                        y: size.height * PageBelly.center
                    )
                    .opacity(min(Double(bite) / PageSlideGeometry.labelFadeDistance, 1) * veil)
            }
        }
        // Three haptics, from ONT. The threshold, felt both ways — ONT :
        // « c'est la même frontière qu'on traverse ». The arrival, duller,
        // like a page that settles. The return, lightest: nothing happened.
        .sensoryFeedback(.impact(weight: .light, intensity: 0.65), trigger: armed) { _, _ in
            settings.hapticsEnabled
        }
        .sensoryFeedback(.impact(weight: .medium, intensity: 0.45), trigger: arrivals) { _, _ in
            settings.hapticsEnabled
        }
        .sensoryFeedback(.impact(weight: .light, intensity: 0.30), trigger: cancellations) { _, _ in
            settings.hapticsEnabled
        }
        .background(
            PageEdgeGestureHost(style: settings.bookPageTurn, actions: edgeActions, link: link)
                .frame(width: 0, height: 0)
        )
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
        .onPreferenceChange(LeafPageSurfaceKey.self) { reported in
            guard let reported else { return }
            Task { @MainActor in surface = reported }
        }
        .background(SystemBackSwipeDisabler(active: pagingActive && neighbour(forward: false) != nil).frame(width: 0, height: 0))
        // The page surface stays left-to-right whatever the interface
        // language: the offsets above are computed by hand. The leaf inside
        // gets the outer direction back.
        .environment(\.layoutDirection, .leftToRight)
        .onDisappear {
            readerMode.leafLeft(position.leafId)
            onDisappear?()
        }
    }

    // MARK: - What the gesture may do

    private var edgeActions: PageEdgeActions {
        PageEdgeActions(
            isEnabled: { pagingActive && !inTransition && live != nil },
            isReadOnly: { live?.locked ?? false },
            hasNeighbour: { forward in neighbour(forward: forward) != nil },
            slideChanged: { dx in advance(dx: dx) },
            slideEnded: { dx, predicted in finish(dx: dx, predictedDx: predicted) },
            curlBegan: { forward in beginCurl(forward: forward) },
            curlEnded: { committed in endCurl(committed: committed) }
        )
    }

    // MARK: - The slide (ONT's `avancer` / `terminer` / `tourner`)

    private func advance(dx: CGFloat) {
        // The axis was decided by the recognizer, once, at 20 points.
        gestureEngaged = true

        let threshold = self.threshold
        let towardNext = dx < 0
        guard let target = neighbour(forward: towardNext) else {
            // At the end of the last book the page resists instead of stopping
            // dead. ONT : « Un arrêt sec se lit comme un défaut. »
            slide = PageSlideGeometry.endResistance(dx: dx, threshold: threshold)
            bite = 0
            return
        }

        let distance = abs(dx)
        direction = towardNext ? -1 : 1
        slide = PageSlideGeometry.slide(distance: distance, threshold: threshold, direction: direction)
        bite = PageSlideGeometry.bite(distance: distance, threshold: threshold)

        // Threshold crossed: build now, while the finger is still down.
        if distance >= threshold, incoming?.leafId != target.leafId, let api = live?.api {
            incoming = tabManager.open(leafId: target.leafId, api: api)
        }

        let shouldArm = PageSlideGeometry.isArmed(distance: distance, threshold: threshold, wasArmed: armed)
        if armed != shouldArm {
            // Ninety milliseconds: quick enough to read as a click, long
            // enough not to flicker when the finger hesitates.
            withAnimation(.easeOut(duration: 0.09)) { armed = shouldArm }
        }
    }

    private func finish(dx: CGFloat, predictedDx: CGFloat) {
        guard gestureEngaged else { return }
        let turns = PageSlideGeometry.turns(
            dx: dx, predictedDx: predictedDx, threshold: threshold, width: size.width)

        // The target follows the release's direction. ONT reused the prebuilt
        // chapter whatever the direction; a finger that crossed one threshold
        // and then flicked the other way would have landed on the wrong side.
        guard turns, let target = neighbour(forward: dx < 0) else {
            // More damped than a bounce: nothing came of it, nothing springs.
            withAnimation(.spring(response: 0.32, dampingFraction: 0.86)) {
                slide = 0
                bite = 0
            }
            // Felt only if the page had really moved.
            if abs(dx) > PageSlideGeometry.feltCancellation { cancellations += 1 }
            incoming = nil
            veil = 1
            armed = false
            gestureEngaged = false
            return
        }
        turn(to: target)
    }

    /// The end of the gesture, as ONT measured it on YouVersion frame by
    /// frame: the swap itself is instant, and only the arrival moves — the new
    /// leaf appears 9 % off its place and settles in 200 ms, decelerating,
    /// never overshooting. ONT : « Un geste confirmé est déjà décidé ;
    /// l'animation n'a plus rien à raconter, elle doit poser la page et se
    /// taire. »
    private func turn(to stop: LeafPageStop) {
        guard let api = live?.api else { return }
        inTransition = true
        // A cache hit when the threshold already built it.
        let target = tabManager.open(leafId: stop.leafId, api: api)
        let entry = -direction * size.width * PageSlideGeometry.entryFraction
        swapLive(to: target, at: position(after: stop, api: api), bridge: link.snapshot(),
                 arrival: .slide(entryOffset: entry))
        incoming = nil
        bite = 0
        veil = 1
        // The photograph carries the page as it was; the live layer resets
        // under it.
        slide = 0
    }

    // MARK: - The curl

    private func beginCurl(forward: Bool) {
        guard let origin = live,
              let next = neighbour(forward: forward)
        else { return }
        inTransition = true
        readingSession?.noteNow()
        curlOrigin = (origin, position)
        glimpse.isActive = true
        swapLive(to: tabManager.open(leafId: next.leafId, api: origin.api),
                 at: position(after: next, api: origin.api), bridge: nil, arrival: .still)
    }

    private func endCurl(committed: Bool) {
        if committed {
            arrivals += 1
            // Only now has the first leaf been left: it could not say so
            // itself when the curl took it off the screen.
            if settings.locksLeafOnLeaving { curlOrigin?.leaf.lockOnLeaving() }
            readingSession?.turned(to: position.leafId)
            curlOrigin = nil
            glimpse.isActive = false
            inTransition = false
        } else if let origin = curlOrigin {
            curlOrigin = nil
            swapLive(to: origin.leaf, at: origin.position, bridge: nil, arrival: .still)
        } else {
            glimpse.isActive = false
            inTransition = false
        }
    }

    // MARK: - Swapping the live leaf

    private func position(after stop: LeafPageStop, api: PinkhaApi) -> LeafPagePosition {
        position.turned(to: stop, openedIn: openedOrder) { leafId, bookId in
            LeafPageOrder.entered(leafId: leafId, bookId: bookId, api: api)
        }
    }

    /// Unmounts the live leaf now and mounts `target` on the next run-loop
    /// turn — see the type's documentation for why it takes two steps.
    ///
    /// `arrived` is evaluated once the leaving leaf is saved: entering a book
    /// reads it, and the way back must name the leaf by its latest title.
    private func swapLive(
        to target: LeafViewModel, at arrived: @autoclosure () -> LeafPagePosition,
        bridge photo: UIImage?, arrival: Arrival
    ) {
        if let leaving = live {
            // `LeafView.onDisappear` flushes too; doing it here first makes
            // the order explicit — the leaf's pending typing burst and title
            // reach SQLite before anything else happens.
            leaving.flushAllBursts()
            leaving.saveTitle()
        }
        // The keyboard belongs to the leaf that leaves.
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        bridge = photo
        scrollTarget = nil
        pending = target
        pendingArrival = arrival
        position = arrived()
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) { live = nil }
    }

    /// Runs once the placeholder has appeared, i.e. once the update that
    /// removed the old leaf — and fired its `onDisappear` — is over.
    private func mountPending() {
        Task { @MainActor in
            guard let target = pending else { return }
            let arrival = pendingArrival
            pending = nil
            pendingArrival = .none

            var transaction = Transaction()
            transaction.disablesAnimations = true
            withTransaction(transaction) {
                if case .slide(let entryOffset) = arrival { slide = entryOffset }
                live = target
                bridge = nil
            }

            switch arrival {
            case .slide:
                arrivals += 1
                // On a later turn, so the leaf is first drawn at its entry
                // offset and only then moves.
                Task { @MainActor in
                    withAnimation(.easeOut(duration: 0.20)) {
                        slide = 0
                    } completion: {
                        direction = 0
                        armed = false
                        gestureEngaged = false
                        inTransition = false
                    }
                }
            case .still:
                if curlOrigin == nil {
                    glimpse.isActive = false
                    inTransition = false
                }
            case .none:
                inTransition = false
            }
        }
    }
}
