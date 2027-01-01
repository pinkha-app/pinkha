import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// The names of the groups in a capsule, under a lens, between the two
/// buttons of the screen. A finger that slides takes the names along and the
/// pages of cards with them; past the last one, it makes a group. A tap goes
/// to a group; held, the capsule opens a menu.
///
/// The names, the pill and the page all come from one position (`GroupPager`),
/// whether the finger is on the bar or on the page.
struct GroupSwitcherBar: View {
    let pager: GroupPager
    let newCard: () -> Void
    let done: () -> Void
    let manageGroups: () -> Void
    /// Let go past the last group: a group is made, or the page comes back.
    let releasePastTheLast: () -> Void
    let isSelecting: Bool
    /// Under a long press, or a right click; and for VoiceOver.
    let menu: @MainActor () -> [CardAction]

    @Environment(RecentsModel.self) private var recents
    @Environment(AppSettings.self) private var settings
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var spacing = PinkhaSpacing()

    init(
        pager: GroupPager,
        newCard: @escaping () -> Void, done: @escaping () -> Void, manageGroups: @escaping () -> Void,
        releasePastTheLast: @escaping () -> Void,
        isSelecting: Bool = false, menu: @escaping @MainActor () -> [CardAction]
    ) {
        self.pager = pager
        self.newCard = newCard
        self.done = done
        self.manageGroups = manageGroups
        self.releasePastTheLast = releasePastTheLast
        self.isSelecting = isSelecting
        self.menu = menu
    }

    /// Where the row was when the finger started to slide; `nil` otherwise.
    @State private var dragStart: CGFloat?
    /// The gesture started on the last group. From another one, a long slide
    /// stops at the last instead of making a group nobody asked for.
    @State private var canPullPastTheLast = false
    @State private var overscroll: CGFloat = 0
    /// Falls back by itself when the menu takes the finger over, where
    /// `onEnded` is never called.
    @GestureState private var isTouching = false
    /// The same finger, known a tenth of a second before `isTouching`: what
    /// is seen starts from here, what acts starts from the gesture.
    @State private var isFingerDown = false
    /// The finger has left, the pill is still finishing to swell.
    @State private var isDeflating = false
    /// The finger has stayed long enough to want the menu.
    @State private var isHoldConfirmed = false
    /// Each contact takes a number: another one calls off the shrinking.
    @State private var touchNumber = 0
    @State private var inflatedAt = ContinuousClock.now
    /// The finger, from the middle of the bar.
    @State private var touchPoint: CGFloat = 0
    /// How much the pill stretches where the finger goes, from −1 to 1.
    @State private var stretch: CGFloat = 0
    @State private var stretchRelease: Task<Void, Never>?
    @State private var isLensShown = false
    /// The finger that is still down opened the menu.
    @State private var isMenuOpened = false
    @State private var menuPresenter = LensMenu.Presenter()
    @State private var isExpanded = false
    /// Each gesture takes a number: what waits for its turn gives up if
    /// another gesture began meanwhile.
    @State private var gestureNumber = 0
    /// The group is held in the middle during a gesture and a moment after;
    /// at rest, the row leans on its edges.
    @State private var isCentered = false
    @State private var barWidth: CGFloat = 0
    @State private var barMiddle: CGFloat = 0
    /// Apart from the names' own size: letting go, the glass bounces under
    /// its resting size, the names do not.
    @State private var glassLift: CGFloat = 1
    /// While the names slide under it, the pill has the width of a magnifying
    /// glass, whatever it covers.
    @State private var isLensWide = false
    /// The names' full widths, and nothing else: measuring their places wrote
    /// a state that drew the row, that was measured again.
    @State private var widths: [String: CGFloat] = [:]

    private static let menuAnchorHeight: CGFloat = 12
    private static var lift: CGFloat { GroupSwitcherMetrics.lift }
    private var lift: CGFloat { isLensShown ? Self.lift : 1 }
    private let height = GroupSwitcherMetrics.barHeight
    private let buttonDiameter = GroupSwitcherMetrics.buttonDiameter

    private var spring: Animation? { reduceMotion ? nil : .spring(duration: 0.4, bounce: 0.18) }
    private var barInset: CGFloat { spacing.xxl + spacing.xs }
    /// Far enough for neither the edge nor the shadow of the glass to show.
    private var hiddenButtonShift: CGFloat { barInset + buttonDiameter / 2 + 27 }

    var body: some View {
        ZStack {
            HStack {
                RoundGlassButton("Open another leaf", systemImage: "plus", diameter: buttonDiameter, action: newCard)
                    .pinkhaAppears(rank: 0)
                    .offset(x: isExpanded ? -hiddenButtonShift : 0)
                Spacer(minLength: 0)
                RoundGlassButton(
                    "Back to reading", systemImage: "checkmark", diameter: buttonDiameter, isProminent: true,
                    action: done
                )
                .pinkhaAppears(rank: 2)
                .offset(x: isExpanded ? hiddenButtonShift : 0)
            }
            .font(.pinkha(.title3).weight(.semibold))
            capsule
                .frame(width: barWidth > 0 ? capsuleWidth : nil)
                .pinkhaAppears(rank: 1)
                .zIndex(1)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { barWidth = $0 }
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).midX } action: { barMiddle = $0 }
        .padding(.horizontal, barInset)
        .padding(.bottom, spacing.l)
        .sensoryFeedback(.selection, trigger: pager.nearest) { _, _ in
            settings.hapticsEnabled && (dragStart != nil || pager.isSwipingPage)
        }
        .onChange(of: pager.isSwipingPage) { _, isSwiping in if isSwiping { open() } else { close() } }
    }

    // MARK: - Opening and closing

    private func open() {
        gestureNumber += 1
        withAnimation(spring) {
            isExpanded = true
            isCentered = true
        }
    }

    /// Three steps, each after the one before is seen: the group rests in the
    /// middle, the capsule takes its width back, the row slides to its edge.
    /// Counted from one instant, as sleeps laid end to end drift.
    private func close(after pause: Int = 720) {
        guard !isSelecting else { return }
        gestureNumber += 1
        guard isExpanded else {
            withAnimation(reduceMotion ? nil : .spring(duration: 0.52, bounce: 0)) { isCentered = false }
            return
        }
        let number = gestureNumber
        let release = ContinuousClock.now
        Task { @MainActor in
            try? await Task.sleep(until: release + .milliseconds(reduceMotion ? 0 : pause))
            guard number == gestureNumber else { return }
            withAnimation(reduceMotion ? nil : .spring(duration: 0.53, bounce: 0)) { isExpanded = false }
            try? await Task.sleep(until: release + .milliseconds(reduceMotion ? 0 : pause + 650))
            guard number == gestureNumber else { return }
            withAnimation(reduceMotion ? nil : .spring(duration: 0.52, bounce: 0)) { isCentered = false }
        }
    }

    /// Brings the bar to rest whatever gesture was left hanging: a place held
    /// under the finger must not outlive the groups it was measured on.
    private func settle(on rank: Int) {
        gestureNumber += 1
        touchNumber += 1
        isDeflating = false
        pager.settle(on: rank)
        withAnimation(spring) {
            dragStart = nil
            overscroll = 0
            isLensShown = false
            isExpanded = isSelecting
            isCentered = isSelecting
        }
        relax()
        withAnimation(glassRebound) {
            glassLift = 1
            isLensWide = false
        }
    }

    /// The glass goes under its resting size before it settles.
    private var glassRebound: Animation? { reduceMotion ? nil : .spring(duration: 0.5, bounce: 0.41) }

    /// Held, it goes on filling until the menu: as long as the finger stays,
    /// something moves forward.
    private func waitForLongPress() {
        guard !Platform.isMac else { return }
        let number = gestureNumber
        var isHeld: Bool { isFingerDown && isLensShown && dragStart == nil && number == gestureNumber }
        if settings.hapticsEnabled { menuPresenter.prepareFeedback() }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(120))
            guard isHeld else { return }
            isHoldConfirmed = true
            if settings.hapticsEnabled { menuPresenter.confirmHold() }
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.42)) { glassLift = GroupSwitcherMetrics.fullestLift }
            try? await Task.sleep(for: .milliseconds(380))
            guard isHeld else { return }
            isMenuOpened = true
            menuPresenter.present(withHaptics: settings.hapticsEnabled)
            settle(on: pager.heading)
        }
    }

    // MARK: - The contact

    private func fingerMoved(isDown: Bool, to location: CGPoint) {
        isFingerDown = isDown
        guard isDown else {
            // A touch the system kept for itself never reaches the gesture:
            // the pill would stay swollen.
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(250))
                guard !isFingerDown, !isTouching, isLensShown else { return }
                settle(on: pager.heading)
            }
            return
        }
        touchPoint = location.x - barMiddle
        // A new finger starts from nothing. After a menu, the end of its
        // gesture is only told at the next touch: one long press out of two
        // was lost, on a phone and never on a simulator.
        isMenuOpened = false
        isHoldConfirmed = false
        dragStart = nil
        inflate()
        waitForLongPress()
    }

    private func inflate() {
        gestureNumber += 1
        touchNumber += 1
        isDeflating = false
        inflatedAt = .now
        pager.hold()
        withAnimation(reduceMotion ? nil : .spring(duration: 0.13, bounce: 0)) { isLensShown = true }
        withAnimation(reduceMotion ? nil : .spring(duration: 0.22, bounce: 0.45)) {
            glassLift = GroupSwitcherMetrics.contactLift
            // A slide whose end was lost would leave it on.
            isLensWide = false
        }
    }

    /// A short touch is seen whole: the finger gone, the pill finishes
    /// swelling, shrinks under its size, then comes back.
    private func deflateAfterTap() {
        let number = touchNumber
        isDeflating = true
        Task { @MainActor in
            try? await Task.sleep(until: inflatedAt + .milliseconds(reduceMotion ? 0 : 190))
            guard number == touchNumber else { return }
            isDeflating = false
            withAnimation(reduceMotion ? nil : .spring(duration: 0.2, bounce: 0)) { isLensShown = false }
            withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.15)) {
                glassLift = GroupSwitcherMetrics.shrunkLift
            }
            try? await Task.sleep(for: .milliseconds(reduceMotion ? 0 : 140))
            guard number == touchNumber else { return }
            withAnimation(reduceMotion ? nil : .spring(duration: 0.42, bounce: 0.55)) { glassLift = 1 }
        }
    }

    private func follow(_ value: DragGesture.Value) {
        touchPoint = value.location.x - barMiddle
        guard !reduceMotion, dragStart != nil else { return }
        let pace = value.velocity.width / GroupSwitcherMetrics.fullStretchVelocity
        withAnimation(.interactiveSpring(duration: 0.16)) { stretch = min(max(pace, -1), 1) }
        stretchRelease?.cancel()
        // A finger that stopped sends nothing more.
        stretchRelease = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(60))
            guard !Task.isCancelled else { return }
            relax()
        }
    }

    private func relax() {
        stretchRelease?.cancel()
        guard stretch != 0 else { return }
        withAnimation(.spring(duration: 0.45, bounce: 0.5)) { stretch = 0 }
    }

    /// How far the pill leans towards the finger.
    private var lean: CGFloat { stretch * GroupSwitcherMetrics.farthestLean }

    private var currentRank: Int {
        recents.groups.firstIndex { $0.id == recents.current.id } ?? 0
    }

    // MARK: - The capsule

    private func edgeFade(in width: CGFloat) -> CGFloat {
        guard !isExpanded, width > 0 else { return 0.12 }
        return min(0.12, GroupRowLayout.restingFade / width)
    }

    /// A window on the row, which is laid out on the whole bar and hangs from
    /// its middle: hung from the edges, the names jumped when a finger took
    /// the bar while it was closing.
    /// From the middle of the bar to the middle of the pill.
    private func lensOffset(in width: CGFloat) -> CGFloat {
        isCentered ? 0 : interpolated { $0.restingOffset(in: width) } - (width / 2 - rowCenter(at: pager.position))
    }

    private var capsule: some View {
        let width = barWidth > 0 ? capsuleWidth : 0
        return Color.clear.overlay {
            let center = rowCenter(at: pager.position)
            let held = -center
            // Apart, to move by itself when the row centres or leans.
            let rest = lensOffset(in: width)
            let lensName = pager.nearest < layout.nameWidths.count
                ? layout.nameWidths[pager.nearest] : GroupSwitcherMetrics.newGroupLens
            row(measured: true, held: held)
                .frame(width: barWidth, height: height)
                // Placed as its copy under the lens, in one block: otherwise
                // it jumps to its place while the copy slides there, and the
                // name shows twice at the edge.
                .geometryGroup()
                .modifier(AnimatedShift(x: rest))
                .mask(
                    LinearGradient(
                        stops: [
                            .init(color: .clear, location: 0),
                            .init(color: .black, location: edgeFade(in: width)),
                            .init(color: .black, location: 1 - edgeFade(in: width)),
                            .init(color: .clear, location: 1),
                        ], startPoint: .leading, endPoint: .trailing
                    )
                    // The pill is a magnifying glass: it alone shows what it
                    // covers, larger. Around it, nothing changes size.
                    .overlay {
                        lensShape(selectedWidth: lensName)
                            .modifier(LensPlace(rest: rest, lean: lean))
                            .blendMode(.destinationOut)
                    }
                    .compositingGroup()
                    .frame(width: width)
                )
                .overlay {
                    lens(held: held, rest: rest, selectedWidth: lensName)
                        .allowsHitTesting(false)
                }
                .frame(width: width, height: height)
                .contentShape(Capsule())
                .gesture(gestures(rowMiddle: held + overscroll + rest))
                .gesture(TouchDown { fingerMoved(isDown: $0, to: $1) })
                .onChange(of: isTouching) { _, touching in
                    // An end told late does not undo the touch under way.
                    guard !touching, !isFingerDown else { return }
                    isMenuOpened = false
                    Task { @MainActor in if isLensShown, !isDeflating { settle(on: pager.heading) } }
                }
                .onChange(of: recents.groups.map(\.id)) { settle(on: currentRank) }
                .modifier(RightClickMenu(actions: menu))
                .onAppear { if isSelecting { isExpanded = true; isCentered = true } }
                .onChange(of: isSelecting) { _, selecting in if selecting { open() } else { close(after: 0) } }
        }
        .frame(height: height)
        .background {
            TouchGlow(isLit: (isTouching || isFingerDown || isDeflating) && !isMenuOpened, radius: 92)
                .offset(x: touchPoint)
                .frame(width: width, height: height)
                .clipShape(Capsule())
        }
        .pinkhaGlassPlate(in: Capsule())
        .overlay(alignment: .top) {
            // Above the bar: the menu starts from the bottom of its button,
            // and would cover the names.
            LensMenu(presenter: menuPresenter, actions: menu)
                .frame(
                    width: (layout.nameWidths.indices.contains(currentRank) ? layout.nameWidths[currentRank] : 0)
                        + spacing.xl, height: Self.menuAnchorHeight)
                .offset(x: lensOffset(in: width), y: -Self.menuAnchorHeight - 8)
                .allowsHitTesting(false)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Leaf groups"))
        .accessibilityIdentifier("group-switcher")
        .accessibilityValue(Text(verbatim: recents.current.title))
        .accessibilityAdjustableAction { direction in
            step(direction == .increment ? 1 : -1)
        }
        .modifier(CardActionsForVoiceOver(actions: menu()))
    }

    private func labelStyle(isCurrent: Bool, isInLens: Bool) -> AnyShapeStyle {
        guard isInLens else { return AnyShapeStyle(.secondary) }
        return isLensShown || !isCurrent ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(0.8))
    }

    /// The row, placed from the middle of the bar.
    private func row(measured: Bool, held: CGFloat) -> some View {
        labels(measured: measured)
            .fixedSize()
            .frame(width: 0, alignment: .leading)
            .offset(x: held)
            .modifier(AnimatedShift(x: overscroll))
    }

    /// One size whatever the reader's text: the capsule has one height.
    private static var nameFont: Font { .system(size: 21.3, weight: .semibold) }

    private func labels(measured: Bool) -> some View {
        HStack(spacing: layout.gap) {
            ForEach(Array(recents.groups.enumerated()), id: \.element.id) { rank, group in
                let isTooLong = (widths[group.id] ?? 0) > layout.longestName
                let name = Text(verbatim: group.title).font(Self.nameFont).lineLimit(1)
                name
                    .foregroundStyle(labelStyle(isCurrent: rank == pager.nearest, isInLens: !measured))
                    .opacity(!measured && pager.isAttracted ? 0 : 1)
                    .fixedSize(horizontal: !isTooLong, vertical: true)
                    .frame(width: isTooLong ? layout.longestName : nil)
                    // The whole name is measured, never the one cut short:
                    // that would hold, be shown whole, and so on.
                    .background {
                        if measured {
                            name.fixedSize().hidden()
                                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                                    guard widths[group.id] != width else { return }
                                    widths[group.id] = width
                                }
                        }
                    }
            }
            Image(systemName: "plus")
                .font(Self.nameFont)
                .foregroundStyle(labelStyle(isCurrent: pager.nearest == recents.groups.count, isInLens: !measured))
                .frame(width: GroupSwitcherMetrics.newGroupWidth)
                .offset(x: newGroupDistance - newGroupSlot)
                .opacity(min(1, pager.pull * 3))
        }
        .padding(.horizontal, spacing.l)
    }

    // MARK: - The group to come

    /// From the middle of the last name to the place of the « + » in the row.
    private var newGroupSlot: CGFloat {
        (layout.nameWidths.last ?? 0) / 2 + layout.gap + GroupSwitcherMetrics.newGroupWidth / 2
    }

    /// How far the row goes from the last name to the « + »: the longer the
    /// name, the further, so that all of it leaves the pill.
    private var newGroupSpan: CGFloat {
        max(newGroupSlot, (layout.nameWidths.last ?? 0) / 2 + GroupSwitcherMetrics.newGroupReach)
    }

    /// The « + » waits at the end of the capsule and trails the finger; past
    /// the notch it joins the lens by itself.
    private var newGroupDistance: CGFloat {
        let farthest = capsuleWidth / 2 - GroupSwitcherMetrics.newGroupWidth
        let waiting = min(GroupSwitcherMetrics.newGroupWait, farthest) - 40 * pager.pull
        let trailing = newGroupSpan * pager.pull + waiting
        return trailing + (newGroupSpan - trailing) * pager.attraction
    }

    // MARK: - The lens

    /// One glass, from pill to lens: at rest the pill of the current group,
    /// under the finger a lens that stays in the middle while names go by.
    private func lens(held: CGFloat, rest: CGFloat, selectedWidth: CGFloat) -> some View {
        ZStack {
            Color.clear
                .modifier(LensGlass(size: glassSize(selectedWidth: selectedWidth)))
                .animation(lensResize, value: pager.nearest)
            row(measured: false, held: held)
                .frame(width: barWidth, height: height)
                .scaleEffect(lift, anchor: .center)
                // The names do not lean with the glass.
                .modifier(AnimatedShift(x: -lean))
                .mask(lensShape(selectedWidth: selectedWidth))
        }
        .frame(width: barWidth, height: height)
        // The glass and its mask move as one: each on its own, the mask
        // trailed and cut the start of the name.
        .modifier(LensPlace(rest: rest, lean: lean))
    }

    private func glassSize(selectedWidth: CGFloat) -> CGSize {
        let restWidth = selectedWidth + spacing.xl
        let width = GroupSwitcherMetrics.lensWidth(
            around: restWidth, lift: glassLift, isSliding: isLensWide && !pager.isAttracted)
        // Stretched, it thins: a drop keeps its volume.
        return CGSize(
            width: width * (1 + 0.12 * abs(stretch)),
            height: (height - 7) * glassLift * (1 - 0.1 * abs(stretch)))
    }

    private func lensShape(selectedWidth: CGFloat) -> some View {
        let size = glassSize(selectedWidth: selectedWidth)
        return Capsule()
            .frame(width: size.width, height: size.height)
            .animation(lensResize, value: pager.nearest)
    }

    private var lensResize: Animation? { reduceMotion ? nil : .spring(duration: 0.4, bounce: 0.4) }

    // MARK: - Measures

    private func layout(selected: Int) -> GroupRowLayout {
        GroupRowLayout(
            nameWidths: recents.groups.map { widths[$0.id] ?? 0 },
            selected: selected,
            margin: spacing.l, idealGap: spacing.xxl, pillOverhang: spacing.xl / 2,
            maxWidth: max(0, barWidth - 2 * (buttonDiameter + spacing.s)),
            minWidth: height * 2)
    }

    private var layout: GroupRowLayout { layout(selected: currentRank) }

    /// A measure of the row at rest, between the two groups the page shows.
    private func interpolated(_ measure: (GroupRowLayout) -> CGFloat) -> CGFloat {
        let position = min(max(pager.position, 0), Double(max(recents.groups.count - 1, 0)))
        let before = position.rounded(.down)
        let from = measure(layout(selected: Int(before)))
        guard position > before else { return from }
        return from + (measure(layout(selected: Int(before) + 1)) - from) * (position - before)
    }

    /// The middles of the names, then that of the « + ».
    private var stops: [CGFloat] {
        let centers = layout.centers
        return centers + [(centers.last ?? 0) + newGroupSpan]
    }

    private func rowCenter(at position: Double) -> CGFloat {
        let stops = stops
        let bounded = min(max(position, 0), Double(stops.count - 1))
        let i = min(Int(bounded), stops.count - 2)
        guard i >= 0 else { return stops.first ?? 0 }
        return stops[i] + (stops[i + 1] - stops[i]) * (bounded - Double(i))
    }

    /// The inverse of `rowCenter`.
    private func position(ofRowPoint point: CGFloat) -> Double {
        let stops = stops
        guard stops.count > 1 else { return 0 }
        let i = min(stops.lastIndex { $0 <= point } ?? 0, stops.count - 2)
        let span = stops[i + 1] - stops[i]
        return Double(i) + Double(span > 0 ? (point - stops[i]) / span : 0)
    }

    private var capsuleWidth: CGFloat {
        isExpanded ? max(0, barWidth - 2 * spacing.xs) : interpolated(\.capsuleWidth)
    }

    // MARK: - The gesture

    private func gestures(rowMiddle: CGFloat) -> some Gesture {
        // In the space of the screen: the capsule widens under the finger,
        // and read in its own space the finger would seem to move with it.
        DragGesture(minimumDistance: 0, coordinateSpace: .global)
            .updating($isTouching) { _, touching, _ in touching = true }
            .onChanged(slide)
            .onEnded { letGo($0, rowMiddle: rowMiddle) }
    }

    private func slide(_ value: DragGesture.Value) {
        guard !isMenuOpened else { return }
        follow(value)
        if !isLensShown && dragStart == nil { inflate() }
        if dragStart == nil {
            // Before that, nothing else: a long press keeps its menu.
            // A finger that holds trembles: it gets the 10 points the system
            // gives its own long presses.
            guard abs(value.translation.width) > (isHoldConfirmed ? 10 : 4) else { return }
            dragStart = rowCenter(at: pager.position)
            withAnimation(spring) {
                glassLift = Self.lift
                isLensWide = true
            }
            canPullPastTheLast = !isSelecting && pager.heading == recents.groups.count - 1
            open()
        }
        guard let dragStart else { return }
        // The lens magnifies what moves under it: divided by as much, the
        // name stays exactly under the finger.
        let wanted = dragStart - value.translation.width / Self.lift
        let centers = layout.centers
        let end = (canPullPastTheLast ? stops.last : centers.last) ?? 0
        let reached = min(max(wanted, centers.first ?? 0), end)
        overscroll = (reached - wanted) * GroupPaging.resistance
        pager.move(to: position(ofRowPoint: reached))
    }

    private func letGo(_ value: DragGesture.Value, rowMiddle: CGFloat) {
        // The finger that opened the menu is no tap.
        guard !isMenuOpened else { return }
        if dragStart != nil, pager.position > Double(recents.groups.count - 1) {
            releasePastTheLast()
        } else if let dragStart {
            pager.settle(
                on: nearestGroup(to: dragStart - value.predictedEndTranslation.width / Self.lift),
                velocity: pageVelocity(ofRow: -value.velocity.width / Self.lift))
        } else {
            tap(nearestGroup(to: value.location.x - barMiddle - rowMiddle))
        }
        if dragStart == nil {
            deflateAfterTap()
        } else {
            withAnimation(reduceMotion ? nil : .spring(duration: 0.2, bounce: 0)) { isLensShown = false }
            withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) {
                dragStart = nil
                overscroll = 0
            }
            // Last: the width of the glass depends on the name under it too,
            // and the last transaction is the one that moves it.
            withAnimation(glassRebound) {
                glassLift = 1
                isLensWide = false
            }
        }
        relax()
        close()
    }

    private func tap(_ group: Int) {
        let isAlreadyThere = pager.landed == group && pager.heading == group
        pager.settle(on: group, duration: 0.32)
        if isAlreadyThere { manageGroups() } else { Haptic.tap() }
    }

    /// A short name is worth a whole page: bounded, or a throw there leaps.
    private func pageVelocity(ofRow velocity: CGFloat) -> Double {
        let centers = layout.centers
        guard centers.count > 1 else { return 0 }
        let i = min(max(Int(pager.position), 0), centers.count - 2)
        let span = centers[i + 1] - centers[i]
        return span > 0 ? min(max(Double(velocity / span), -6), 6) : 0
    }

    private func nearestGroup(to point: CGFloat) -> Int {
        layout.centers.enumerated().min { abs($0.element - point) < abs($1.element - point) }?.offset ?? 0
    }

    private func step(_ delta: Int) {
        let next = min(max(currentRank + delta, 0), recents.groups.count - 1)
        guard recents.groups.indices.contains(next) else { return }
        recents.select(group: recents.groups[next].id)
    }
}

/// The Mac's way to the same menu.
private struct RightClickMenu: ViewModifier {
    let actions: @MainActor () -> [CardAction]

    func body(content: Content) -> some View {
        if Platform.isMac {
            content.contextMenu { MenuItems(actions: actions()).tint(.primary) }
        } else {
            content
        }
    }
}

/// A shift the finger does not interrupt. Under a plain `offset` the place of
/// the names is one value: the finger, which changes it without an animation,
/// cut short the spring that was taking them to the middle.
private struct AnimatedShift: ViewModifier, @MainActor Animatable {
    var x: CGFloat

    var animatableData: CGFloat {
        get { x }
        set { x = newValue }
    }

    func body(content: Content) -> some View { content.offset(x: x) }
}

/// Where the pill is: its place in the bar, and its lean towards the finger.
/// Two springs, so two shifts: added up, the last one to start carried the
/// other away.
private struct LensPlace: ViewModifier {
    let rest: CGFloat
    let lean: CGFloat

    func body(content: Content) -> some View {
        content
            .geometryGroup()
            .modifier(AnimatedShift(x: lean))
            .geometryGroup()
            .modifier(AnimatedShift(x: rest))
    }
}

/// The glass drawn at each width of its spring: in a frame that SwiftUI moved
/// alone, it jumped to its last width while the mask of the names moved.
private struct LensGlass: ViewModifier, @MainActor Animatable {
    var size: CGSize

    var animatableData: CGSize.AnimatableData {
        get { size.animatableData }
        set { size.animatableData = newValue }
    }

    func body(content: Content) -> some View {
        content
            .frame(width: max(0, size.width), height: max(0, size.height))
            .pinkhaGlassCapsule(in: Capsule())
    }
}

enum GroupSwitcherMetrics {
    /// How much bigger the names are under the lens.
    static let lift: CGFloat = 1.14
    /// The pill at the contact, before it is known what the finger wants.
    static let contactLift: CGFloat = 1.22
    /// Just before the menu, under a finger that holds.
    static let fullestLift: CGFloat = 1.28
    /// The hollow after a short touch.
    static let shrunkLift: CGFloat = 0.9
    /// The finger's speed, in points per second, that stretches it fully.
    static let fullStretchVelocity: CGFloat = 1400
    static let farthestLean: CGFloat = 7
    static let minimumLensWidth: CGFloat = 112

    /// The width of the pill around a name. It swells and shrinks in
    /// proportion to what it holds: brought to the magnifying glass's width at
    /// each touch, « lol » went from 54 to 145 points, then to a line.
    static func lensWidth(around restWidth: CGFloat, lift glassLift: CGFloat, isSliding: Bool) -> CGFloat {
        max(restWidth, isSliding ? minimumLensWidth / lift : 0) * glassLift
    }

    static let barHeight: CGFloat = 48
    static let buttonDiameter: CGFloat = 49
    static let newGroupWidth: CGFloat = 20
    /// The lens around the « + » keeps the size of a short name.
    static let newGroupLens: CGFloat = 52
    /// From the end of the last name to the middle of the « + ».
    static let newGroupReach: CGFloat = 48
    /// Where the « + » waits, from the middle of the bar.
    static let newGroupWait: CGFloat = 139
}
