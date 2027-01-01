import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// The names of the groups in a capsule, under a lens, between the two
/// buttons of the screen. A finger that slides takes the names along and the
/// pages of cards with them; a tap goes to a group; held, it opens a menu.
///
/// ## Letting go, in three steps
///
/// The lens deflates and the chosen name comes to the centre; at 720 ms the
/// capsule takes its width back and the buttons return; at 1 370 ms the row
/// slides to its resting place. Each step gives up if another gesture began
/// meanwhile (`gestureNumber`).
struct GroupSwitcherBar<CapsuleMenu: View>: View {
    @Binding var pagePosition: Double
    @Binding var isSwitching: Bool
    let newCard: () -> Void
    let done: () -> Void
    let manageGroups: () -> Void
    let isSelecting: Bool
    let capsuleMenu: () -> CapsuleMenu

    @Environment(RecentsModel.self) private var recents
    @Environment(AppSettings.self) private var settings
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var spacing = PinkhaSpacing()

    init(
        pagePosition: Binding<Double>, isSwitching: Binding<Bool>,
        newCard: @escaping () -> Void, done: @escaping () -> Void, manageGroups: @escaping () -> Void,
        isSelecting: Bool = false, @ViewBuilder capsuleMenu: @escaping () -> CapsuleMenu
    ) {
        _pagePosition = pagePosition
        _isSwitching = isSwitching
        self.newCard = newCard
        self.done = done
        self.manageGroups = manageGroups
        self.isSelecting = isSelecting
        self.capsuleMenu = capsuleMenu
    }

    /// While cards are chosen the names stay in reach, the capsule open.
    private func followSelection(_ selecting: Bool) {
        gestureNumber += 1
        if selecting {
            withAnimation(spring) {
                isExpanded = true
                holdsCenter = true
                heldOffset = nil
            }
        } else {
            let number = gestureNumber
            withAnimation(reduceMotion ? nil : .spring(duration: 0.53, bounce: 0)) { isExpanded = false }
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(reduceMotion ? 0 : 450))
                guard number == gestureNumber, scrollDX == nil else { return }
                withAnimation(reduceMotion ? nil : .spring(duration: 0.52, bounce: 0)) { holdsCenter = false }
            }
        }
    }

    /// How far the finger has pulled the row; `nil` at rest.
    @State private var scrollDX: CGFloat?
    @State private var isLensShown = false
    @State private var isExpanded = false
    @State private var gestureNumber = 0
    @State private var heldOffset: CGFloat?
    @State private var holdsCenter = false
    @State private var barWidth: CGFloat = 0
    @State private var rowAnimation: Animation? = PinkhaMotion.page
    @State private var glassLift: CGFloat = 1

    private static var lift: CGFloat { GroupSwitcherMetrics.lift }
    private static var minimumLensWidth: CGFloat { GroupSwitcherMetrics.minimumLensWidth }
    private var lift: CGFloat { isLensShown ? Self.lift : 1 }
    /// The names' own widths, before any is cut short.
    @State private var fullWidths: [String: CGFloat] = [:]
    private var widths: [String: CGFloat] { fullWidths.mapValues { min($0, longestName) } }
    @State private var trackWidth: CGFloat = 0
    /// The group the finger started from: the row is measured from it while
    /// the current one changes under the lens.
    @State private var anchor: String?

    /// One size whatever the reader's text: the capsule has one height.
    private static var nameSize: CGFloat { 21.3 }

    private let height: CGFloat = Self.barHeight
    static var barHeight: CGFloat { GroupSwitcherMetrics.barHeight }

    private var isScrubbing: Bool { isExpanded }

    /// Falls back by itself when the menu takes the finger over, where
    /// `onEnded` is never called.
    @GestureState private var isTouched = false

    private func letGoIfCancelled() {
        guard isLensShown else { return }
        gestureNumber += 1
        withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) {
            isLensShown = false
            glassLift = 1
            scrollDX = nil
            anchor = nil
            heldOffset = nil
            if !isSelecting { isExpanded = false; holdsCenter = false }
        }
        isSwitching = false
    }

    private let buttonDiameter: CGFloat = Self.buttonDiameter
    static var buttonDiameter: CGFloat { GroupSwitcherMetrics.buttonDiameter }

    private var spring: Animation? { reduceMotion ? nil : .spring(duration: 0.4, bounce: 0.18) }

    private var hiddenButtonShift: CGFloat { barInset + Self.buttonDiameter / 2 + 27 }
    private var barInset: CGFloat { spacing.xxl + spacing.xs }

    var body: some View {
        ZStack {
            HStack {
                RoundGlassButton("Open another leaf", systemImage: "plus", diameter: Self.buttonDiameter, action: newCard)
                    .pinkhaAppears(rank: 0)
                    .offset(x: isScrubbing ? -hiddenButtonShift : 0)
                Spacer(minLength: 0)
                RoundGlassButton(
                    "Back to reading", systemImage: "checkmark", diameter: Self.buttonDiameter, isProminent: true,
                    action: done
                )
                .pinkhaAppears(rank: 2)
                .offset(x: isScrubbing ? hiddenButtonShift : 0)
            }
            .font(.pinkha(.title3).weight(.semibold))
            capsule
                .frame(width: barWidth > 0 ? capsuleWidth : nil)
                .animation(rowAnimation, value: recents.current.id)
                .pinkhaAppears(rank: 1)
                .zIndex(1)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { barWidth = $0 }
        .padding(.horizontal, barInset)
        .padding(.bottom, spacing.l)
        .sensoryFeedback(.selection, trigger: recents.current.id) { _, _ in settings.hapticsEnabled }
    }

    private var capsule: some View {
        GeometryReader { box in
            let width = box.size.width
            let base = centeredOffset(on: anchor ?? recents.current.id, in: width)
            let offset = scrollDX.map { base + $0 }
                ?? (holdsCenter ? centeredOffset(on: recents.current.id, in: width) : nil)
                ?? heldOffset ?? restingOffset(in: width)
            let lensLabelWidth = widths[recents.current.id] ?? 80
            let pillX = (centers[recents.current.id] ?? width / 2) + offset
            ZStack(alignment: .leading) {
                labels(measured: true)
                    .offset(x: offset)
                    .animation(rowAnimation, value: recents.current.id)
                    .frame(width: width, height: box.size.height, alignment: .leading)
                    .scaleEffect(lift, anchor: .center)
            }
            .frame(width: width, height: box.size.height, alignment: .leading)
            .clipped()
            .mask(
                LinearGradient(
                    stops: [
                        .init(color: .clear, location: 0),
                        .init(color: .black, location: 0.12),
                        .init(color: .black, location: 0.88),
                        .init(color: .clear, location: 1),
                    ], startPoint: .leading, endPoint: .trailing)
            )
            .overlay {
                lens(width: width, offset: offset, selectedWidth: lensLabelWidth,
                     x: scrollDX == nil ? pillX : width / 2)
                    .allowsHitTesting(false)
            }
            .contentShape(Capsule())
            .gesture(
                gestures(width: width, base: base, offset: offset, capsuleMinX: box.frame(in: .global).minX))
            .contextMenu { capsuleMenu().tint(.primary) }
            .onAppear { trackWidth = box.size.width }
            .onAppear { if isSelecting { isExpanded = true; holdsCenter = true } }
            // A group made or gone moves every name: the offset held for the
            // finger that has left would take the capsule off its names.
            .onChange(of: recents.groups.map(\.id)) { heldOffset = nil }
            .onChange(of: isTouched) { _, touched in if !touched { letGoIfCancelled() } }
            .onChange(of: isSelecting) { _, selecting in followSelection(selecting) }
            .onChange(of: box.size.width) { _, new in trackWidth = new }
        }
        .frame(height: height)
        .pinkhaGlassPlate(in: Capsule())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Leaf groups"))
        .accessibilityIdentifier("group-switcher")
        .accessibilityValue(Text(verbatim: recents.current.title))
        .accessibilityAdjustableAction { direction in
            step(direction == .increment ? 1 : -1)
        }
    }

    private var labelGap: CGFloat { spacing.xxl }

    /// A longer name is cut short: its lens would cover the two buttons.
    private var longestName: CGFloat {
        guard barWidth > 0 else { return .infinity }
        return max(Self.barHeight, maxCapsuleWidth - 2 * spacing.l)
    }

    private func labelStyle(isCurrent: Bool, isInLens: Bool) -> AnyShapeStyle {
        if isLensShown { return isInLens ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary) }
        return isCurrent ? AnyShapeStyle(.primary.opacity(0.8)) : AnyShapeStyle(.secondary)
    }

    private func name(of group: RecentGroupFfi) -> some View {
        Text(verbatim: group.title)
            .font(.system(size: Self.nameSize, weight: .semibold))
            .lineLimit(1)
    }

    private func labels(measured: Bool) -> some View {
        HStack(spacing: labelGap) {
            ForEach(recents.groups, id: \.id) { group in
                let isCurrent = group.id == recents.current.id
                let isTooLong = (fullWidths[group.id] ?? 0) > longestName
                name(of: group)
                    .foregroundStyle(labelStyle(isCurrent: isCurrent, isInLens: !measured))
                    .frame(width: isTooLong ? longestName : nil)
                    .fixedSize()
                    .background {
                        if measured {
                            name(of: group)
                                .fixedSize()
                                .hidden()
                                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                                    fullWidths[group.id] = width
                                }
                        }
                    }
            }
        }
        .padding(.horizontal, spacing.l)
    }

    private func lens(width: CGFloat, offset: CGFloat, selectedWidth: CGFloat, x: CGFloat) -> some View {
        let restWidth = selectedWidth + spacing.xl
        let lensWidth = max(restWidth * Self.lift, Self.minimumLensWidth)
        let inflation = (glassLift - 1) / (Self.lift - 1)
        let glassWidth = restWidth + (lensWidth - restWidth) * inflation
        let glassHeight = (height - 7) * glassLift
        let shift = x - width / 2
        return ZStack {
            Capsule()
                .fill(.clear)
                .frame(width: glassWidth, height: glassHeight)
                .animation(lensResize, value: recents.current.id)
                .pinkhaGlassCapsule(in: Capsule())
                .offset(x: shift)
            labels(measured: false)
                .offset(x: offset)
                .animation(rowAnimation, value: recents.current.id)
                .frame(width: width, height: height, alignment: .leading)
                .scaleEffect(lift, anchor: .center)
                .mask(
                    Capsule().frame(width: glassWidth, height: glassHeight)
                        .animation(lensResize, value: recents.current.id)
                        .offset(x: shift))
        }
        .frame(width: width, height: height)
    }

    private var centers: [String: CGFloat] {
        var x = spacing.l
        var result: [String: CGFloat] = [:]
        for group in recents.groups {
            let width = widths[group.id] ?? 0
            result[group.id] = x + width / 2
            x += width + labelGap
        }
        return result
    }

    private var rowWidth: CGFloat {
        let groups = recents.groups
        let names = groups.reduce(CGFloat(0)) { $0 + (widths[$1.id] ?? 0) }
        return spacing.l * 2 + names + labelGap * CGFloat(max(groups.count - 1, 0))
    }

    private var maxCapsuleWidth: CGFloat { max(0, barWidth - 2 * (buttonDiameter + spacing.s)) }

    private var neededWidth: CGFloat {
        let groups = recents.groups
        guard let selected = groups.firstIndex(where: { $0.id == recents.current.id }) else { return 0 }
        let last = groups[max(selected, min(1, groups.count - 1))].id
        let center = centers[last] ?? 0
        let half = (widths[last] ?? 0) / 2
        return center + half + spacing.l
    }

    private var capsuleWidth: CGFloat {
        if isScrubbing { return max(0, barWidth - 2 * spacing.xs) }
        return min(maxCapsuleWidth, max(neededWidth, height * 2))
    }

    private func restingOffset(in width: CGFloat) -> CGFloat {
        if neededWidth <= maxCapsuleWidth {
            return GroupSwitcherMetrics.centringOffset(rowWidth: rowWidth, in: width)
        }
        let centered = centeredOffset(on: recents.current.id, in: width)
        let lowest = min(0, width - rowWidth)
        return min(max(centered, lowest), 0)
    }

    private var lensResize: Animation? { reduceMotion ? nil : .spring(duration: 0.4, bounce: 0.4) }

    private func centeredOffset(on group: String, in width: CGFloat) -> CGFloat {
        guard let center = centers[group] else { return 0 }
        return width / 2 - center
    }

    private func gestures(width: CGFloat, base: CGFloat, offset: CGFloat, capsuleMinX: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .global)
            .updating($isTouched) { _, touched, _ in touched = true }
            .onChanged { value in
                if !isLensShown && scrollDX == nil {
                    gestureNumber += 1
                    heldOffset = offset
                    holdsCenter = false
                    withAnimation(reduceMotion ? nil : .spring(duration: 0.2, bounce: 0)) {
                        isLensShown = true
                        glassLift = Self.lift
                    }
                }
                if scrollDX == nil {
                    guard abs(value.translation.width) > 4 else { return }
                    anchor = recents.current.id
                    isSwitching = true
                    withAnimation(spring) { scrollDX = 0 }
                    if !isExpanded {
                        withAnimation(spring) { isExpanded = true }
                    }
                }
                let dx = rubberBand(value.translation.width / Self.lift, width: width, base: base)
                scrollDX = dx
                follow(width / 2 - (base + dx))
            }
            .onEnded { value in
                if scrollDX == nil {
                    let touched = nearest(to: value.location.x - capsuleMinX - offset)
                    if touched == recents.current.id {
                        heldOffset = nil
                        manageGroups()
                    } else {
                        let tap = Animation.spring(duration: 0.32, bounce: 0)
                        rowAnimation = tap
                        withAnimation(tap) {
                            heldOffset = nil
                            holdsCenter = isSelecting
                            select(nearestTo: value.location.x - capsuleMinX - offset)
                        }
                        Task { @MainActor in
                            try? await Task.sleep(for: .milliseconds(400))
                            rowAnimation = PinkhaMotion.page
                        }
                    }
                } else {
                    select(nearestTo: width / 2 - (base + value.predictedEndTranslation.width / Self.lift))
                    withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) {
                        holdsCenter = true
                        heldOffset = nil
                    }
                }
                withAnimation(reduceMotion ? nil : .spring(duration: 0.2, bounce: 0)) {
                    isLensShown = false
                }
                withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) {
                    scrollDX = nil
                    anchor = nil
                }
                withAnimation(reduceMotion ? nil : .spring(duration: 0.5, bounce: 0.41)) {
                    glassLift = 1
                }
                let index = Double(recents.groups.firstIndex { $0.id == recents.current.id } ?? 0)
                withAnimation(reduceMotion ? nil : PinkhaMotion.page) { pagePosition = index }
                isSwitching = false
                guard isExpanded, !isSelecting else { return }
                let number = gestureNumber
                let release = ContinuousClock.now
                Task { @MainActor in
                    try? await Task.sleep(until: release + .milliseconds(reduceMotion ? 0 : 720))
                    guard number == gestureNumber, scrollDX == nil else { return }
                    withAnimation(reduceMotion ? nil : .spring(duration: 0.53, bounce: 0)) { isExpanded = false }
                    try? await Task.sleep(until: release + .milliseconds(reduceMotion ? 0 : 1370))
                    guard number == gestureNumber, scrollDX == nil else { return }
                    withAnimation(reduceMotion ? nil : .spring(duration: 0.52, bounce: 0)) { holdsCenter = false }
                }
            }
    }

    private func rubberBand(_ dx: CGFloat, width: CGFloat, base: CGFloat) -> CGFloat {
        let points = recents.groups.compactMap { centers[$0.id] }
        guard let first = points.first, let last = points.last else { return dx }
        let lowest = width / 2 - base - last  // the last group at the centre
        let highest = width / 2 - base - first  // the first one
        if dx < lowest { return lowest + (dx - lowest) * 0.3 }
        if dx > highest { return highest + (dx - highest) * 0.3 }
        return dx
    }

    private func follow(_ inRow: CGFloat) {
        pagePosition = fractionalIndex(at: inRow)
        select(nearestTo: inRow)
    }

    private func fractionalIndex(at inRow: CGFloat) -> Double {
        let points = recents.groups.compactMap { centers[$0.id] }
        guard let first = points.first, let last = points.last, points.count > 1 else { return 0 }
        if inRow <= first { return 0 }
        if inRow >= last { return Double(points.count - 1) }
        let i = points.lastIndex { $0 <= inRow } ?? 0
        let span = points[i + 1] - points[i]
        return Double(i) + Double(span > 0 ? (inRow - points[i]) / span : 0)
    }

    private func nearest(to inRow: CGFloat) -> String? {
        centers.min(by: { abs($0.value - inRow) < abs($1.value - inRow) })?.key
    }

    private func select(nearestTo inRow: CGFloat) {
        guard let nearest = nearest(to: inRow), nearest != recents.current.id else { return }
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { recents.select(group: nearest) }
    }

    private func step(_ delta: Int) {
        let groups = recents.groups
        guard let i = groups.firstIndex(where: { $0.id == recents.current.id }) else { return }
        let next = min(max(i + delta, 0), groups.count - 1)
        recents.select(group: groups[next].id)
    }
}

enum GroupSwitcherMetrics {
    /// How much bigger the names are under the lens.
    static let lift: CGFloat = 1.14
    static let minimumLensWidth: CGFloat = 112
    static let barHeight: CGFloat = 48
    static let buttonDiameter: CGFloat = 49

    /// The capsule has a least width: a short name alone does not fill it,
    /// and sits in its middle. A row that overflows starts at its edge.
    static func centringOffset(rowWidth: CGFloat, in width: CGFloat) -> CGFloat {
        max(0, (width - rowWidth) / 2)
    }
}
