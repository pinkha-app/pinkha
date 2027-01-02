import LeafFeature
import PinkhaComposer
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// The leaves kept open, as cards, in groups that lie side by side.
///
/// Rust says what the cards are (`RecentsModel`); this is where they are
/// looked at, moved, put away and opened. A leaf opens in the Library, at the
/// line it was left on.
///
/// ## Two kinds of frames
///
/// `reach.places` are the cards' places in the scrolled content: they change
/// when the grid is laid out, not when it scrolls. `reach.frames` are their
/// places in the window, for the finger, and change on every frame of a
/// scroll. Neither is observed; only the place of the card being read draws
/// something, its outline, and it says so (`activePlace`).
public struct RecentsView: View {
    @Environment(RecentsModel.self) var recents
    @Environment(Composer.self) var composer
    @Environment(AppSettings.self) var settings
    @Environment(PinkhaStore.self) var store
    @Environment(AmbientLight.self) private var ambient
    @Environment(CardPictures.self) var pictures: CardPictures?
    @Environment(\.accessibilityReduceMotion) var reduceMotion
    @Environment(\.colorScheme) var colorScheme
    @Environment(\.dynamicTypeSize) private var textSize
    @Environment(\.horizontalSizeClass) private var widthClass
    @Environment(\.self) var environment
    @Environment(\.displayScale) var displayScale
    var spacing = PinkhaSpacing()
    var barButton = PinkhaBarButtonMetrics()
    @ScaledMetric(relativeTo: .largeTitle) private var titleToGrid: CGFloat = 17

    // Naming
    @State var isNamingGroup = false
    @State var newGroupName = ""
    @State var newGroupTakes: NewGroupTakes = .nothing
    @State var isRenamingGroup = false
    @State private var renamedGroupName = ""
    @State private var renameSelection: TextSelection?
    @FocusState private var isTitleFocused: Bool

    @State var isShowingGroups = false
    /// `nil` outside of selection; it spans the groups.
    @State var selection: Set<String>?

    // Opening
    @State var stage = CardOpeningStage()

    // The held card
    @State var dragging: String?
    @State var dragOrigin: CGRect?
    @State var reach = Reach()
    @State var pageScrolls: [String: ScrollPosition] = [:]
    @State var isHeldCardDropped = false
    @State var landing: (card: String, from: CGSize)?
    @State var lifted: String?

    // The pages
    @State var pager = GroupPager()
    /// A group pulled out past the last one is being named.
    @State var isCreatingGroup = false
    @State var createdGroupName = ""
    @FocusState var isCreatedNameFocused: Bool
    /// The card whose menu is open: its place empties, its page is above.
    @State private var raisedByMenu: String?
    /// The card the frame is going to: it waits for it before showing its own.
    @State private var outlineDestination: String?
    /// Where the outline is: the card being read, in the scrolled content.
    @State private var activePlace: CGRect = .zero
    @State private var hasSettledIn = false

    // Search
    @State var isSearching = false
    @State private var areTopButtonsAway = false
    @State private var query = ""
    @State private var found: Set<String>?
    @FocusState private var isQueryFocused: Bool

    @State var copies = 0
    @Environment(BriefMessages.self) var messages: BriefMessages?
    @State private var photographer: PagePhotographer?

    enum NewGroupTakes: Equatable {
        case nothing
        case moving(Set<String>)
        case duplicating(String)
    }

    static let minimumCardWidth: CGFloat = 150

    public init() {}

    public var body: some View {
        NavigationStack {
            content
                .background(Color.pinkhaGround.ignoresSafeArea())
                .toolbar(.hidden, for: .navigationBar)
                .macFloatingShowSidebarButton()
                .navigationTitle("Desk")
                .alert("New group", isPresented: $isNamingGroup) {
                    TextField("Group name", text: $newGroupName)
                    Button("Create", action: createGroup)
                    Button("Cancel", role: .cancel) { newGroupName = "" }
                }
                .sheet(isPresented: $isShowingGroups) {
                    GroupsSheet(
                        text: { group in group.cards.map(reference).joined(separator: "\n\n") },
                        open: { group, card in
                            isShowingGroups = false
                            selection = nil
                            recents.select(group: group.id)
                            enter(card)
                        },
                        openSettings: {
                            isShowingGroups = false
                            composer.showingSettings = true
                        })
                    // A sheet does not reliably inherit them (cf. BackupView).
                    .environment(recents).environment(settings).environment(messages)
                }
                .errorAlert(message: Bindable(recents).errorMessage)
                .sensoryFeedback(.success, trigger: copies) { _, _ in settings.hapticsEnabled }
        }
    }

    // MARK: - What is shown

    private func shown(_ group: RecentGroupFfi) -> [RecentCardFfi] {
        guard let found else { return group.cards }
        return group.cards.filter { found.contains($0.id) }
    }

    /// Search is open and nothing is asked yet: the grid waits behind a veil.
    private var isGridVeiled: Bool { isSearching && query.isEmpty }
    var canReorder: Bool { selection == nil && !isSearching }
    var settling: Animation? { reduceMotion ? nil : PinkhaMotion.settle }

    /// At the accessibility sizes a title needs the width of a phone: two
    /// cards side by side would leave it two letters.
    private var cardWidth: CGFloat {
        if textSize.isAccessibilitySize { return 300 }
        return widthClass == .regular ? 210 : Self.minimumCardWidth
    }

    /// The bars stop growing where the system's do; held, their buttons show
    /// themselves large.
    static let largestTextInBars = DynamicTypeSize.xxxLarge

    private var content: some View {
        GeometryReader { screen in
            let groups = recents.groups
            ZStack(alignment: .topLeading) {
                NewGroupReveal(
                    pager: pager, pageWidth: screen.size.width, screenInsets: screen.safeAreaInsets,
                    isNaming: isCreatingGroup, name: $createdGroupName, isFocused: $isCreatedNameFocused,
                    create: createPulledGroup)
                HStack(spacing: 0) {
                    ForEach(Array(groups.enumerated()), id: \.element.id) { index, group in
                        Group {
                            if pager.mounted.contains(index) { groupPage(group) } else { Color.clear }
                        }
                        .frame(width: screen.size.width)
                        .modifier(TouchableWhenHeaded(pager: pager, rank: index))
                        .accessibilityHidden(isCreatingGroup || group.id != recents.current.id)
                    }
                }
                .modifier(FollowsGroupPager(pager: pager, pageWidth: screen.size.width))
                .frame(width: screen.size.width, alignment: .leading)
            }
            .contentShape(Rectangle())
            .gesture(pageSwipe(across: screen.size.width))
        }
        .safeAreaInset(edge: .top, spacing: 0) { floatingButtons.hidden() }
        .blur(radius: isGridVeiled ? 16 : 0)
        .overlay(alignment: .top) {
            floatingButtons
                .blur(radius: areTopButtonsAway ? 16 : 0)
                .offset(y: areTopButtonsAway ? -120 : 0)
                .accessibilityHidden(areTopButtonsAway)
        }
        .overlay {
            if isGridVeiled {
                Color.black.opacity(colorScheme == .dark ? 0.35 : 0.15)
                    .ignoresSafeArea()
                    .contentShape(Rectangle())
                    .onTapGesture(perform: closeSearch)
                    .accessibilityHidden(true)
                    .transition(.opacity)
            }
        }
        .briefMessages(messages)
        .safeAreaInset(edge: .bottom) { bottomBar.dynamicTypeSize(...Self.largestTextInBars) }
        .ignoresSafeArea(.keyboard, edges: isSearching ? [] : .bottom)
        .overlay {
            DropCatcher(
                isActive: dragging != nil,
                moved: { finger in
                    reach.finger = finger
                    moveHeldCard(fingerAt: finger)
                    autoscrollIfNeeded()
                },
                slotCenter: { dragging.flatMap(faceCenter) },
                dropped: dropHeldCard,
                landed: { endDragging() })
            .ignoresSafeArea()
            .allowsHitTesting(dragging != nil)
        }
        .background(WindowReader { reach.window = $0 }.frame(width: 0, height: 0))
        .onAppear {
            if !isCreatingGroup { pager.jump(to: currentRank) }
            photographer = photographer ?? pictures.map(PagePhotographer.init)
            pager.onMotion = { [photographer] isMoving in photographer?.isHeld = isMoving }
            photograph(after: .milliseconds(700))
        }
        .onDisappear { photographer?.stop() }
        .task {
            // Cards come in one after the other when the screen opens; one
            // that scrolls in later is simply there.
            try? await Task.sleep(for: .milliseconds(900))
            hasSettledIn = true
        }
        .onChange(of: recents.groups.count, initial: true) { _, count in pager.lastGroup = max(0, count - 1) }
        .onChange(of: reduceMotion, initial: true) { _, reduces in pager.reduceMotion = reduces }
        .onChange(of: recents.current.id) { photograph() }
        // The rank, not the group: deleting one that stands before the
        // current one moves it without changing it.
        .onChange(of: currentRank) {
            guard pager.heading != currentRank else { return }
            pager.settle(on: currentRank)
        }
        .onChange(of: pager.landed) { adoptTheLandedGroup() }
        .onChange(of: recents.groups) {
            forgetClosedPictures()
            if !query.isEmpty { found = recents.matches(query) }
            photograph()
        }
        .onChange(of: messages?.current?.id) { forgetClosedPictures() }
        .onChange(of: latest) { before, now in
            guard before.group == now.group, now.openedAt > before.openedAt else { return }
            reach.restingScrolls[now.group] = nil
            pageScrolls[now.group]?.scrollTo(edge: .top)
        }
        .onChange(of: look) { photograph() }
        // A phone on its side took no picture. The window's width is not
        // observed: `look` alone does not see it turn.
        .onGeometryChange(for: Bool.self) { $0.size.width > $0.size.height } action: { _ in photograph() }
        .onChange(of: query) { _, query in
            withAnimation(reduceMotion ? nil : PinkhaMotion.default) { found = recents.matches(query) }
        }
    }

    @ViewBuilder
    private var bottomBar: some View {
        if isSearching {
            CardSearchBar(query: $query, isFocused: $isQueryFocused, close: closeSearch)
                .transition(.identity)
        } else {
            GroupSwitcherBar(
                pager: pager,
                newCard: goToLibrary, done: backToReading, manageGroups: { isShowingGroups = true },
                releasePastTheLast: { release(velocity: 0) },
                isSelecting: selection != nil, menu: capsuleMenu)
            // The keyboard takes its place while a group is named.
            .opacity(isCreatingGroup ? 0 : 1)
            .allowsHitTesting(!isCreatingGroup)
            .accessibilityHidden(isCreatingGroup)
            .transition(.asymmetric(insertion: .offset(y: 52).combined(with: .opacity), removal: .identity))
        }
    }

    // MARK: - Pictures

    private var look: PageLook? {
        reach.window.map {
            PageLook(
                settings: settings, ambient: ambient, width: PagePicture.width(onScreen: $0.bounds.width),
                textSize: textSize)
        }
    }

    /// Brings the pictures of the cards in sight up to date, a few pages at a
    /// time, while nothing moves.
    func photograph(after delay: Duration = .milliseconds(150)) {
        guard let window = reach.window, let photographer, composer.selectedTab == .recents else { return }
        let current = recents.current.cards
        let inSight = current.filter { reach.visible.contains($0.id) }
        photographer.photograph(
            inSight.isEmpty ? Array(current.prefix(12)) : inSight, in: window,
            studio: .init(settings: settings, ambient: ambient, store: store, textSize: textSize), after: delay)
    }

    /// Not while closing can be undone: the cards would come back blank.
    private func forgetClosedPictures() {
        // A turn later: the cards leave before the offer to undo is made, and
        // the offer goes before the cards are back.
        Task { @MainActor in
            guard messages?.current == nil else { return }
            pictures?.keepOnly(Set(recents.allCards.map(\.id)))
        }
    }

    private struct Latest: Equatable {
        let group: String
        let openedAt: String
    }

    /// The first card and when it was opened. A later one means that a leaf
    /// was opened and went first: the reader, coming back, finds it without
    /// scrolling. Closing the first card is not that: the next one is older.
    private var latest: Latest {
        let first = recents.current.cards.first { !$0.isPinned }
        return Latest(group: recents.current.id, openedAt: first?.openedAt ?? "")
    }

    // MARK: - One group

    private func groupPage(_ group: RecentGroupFfi) -> some View {
        let isCurrent = group.id == recents.current.id
        let cards = shown(group).filter { !$0.isPinned }
        let pinned = shown(group).filter(\.isPinned)
        return ScrollView {
            VStack(spacing: 0) {
                groupTitle(group, isCurrent: isCurrent)
                if !pinned.isEmpty { pinnedRow(pinned, of: group) }
                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: cardWidth), spacing: spacing.m, alignment: .top)],
                    spacing: spacing.m
                ) {
                    ForEach(Array(cards.enumerated()), id: \.element.id) { rank, card in
                        cell(card, in: group).pinkhaAppears(rank: hasSettledIn ? nil : rank)
                    }
                    if selection == nil && !isSearching {
                        NewCard(open: goToLibrary).pinkhaAppears(rank: hasSettledIn ? nil : cards.count)
                    }
                }
                .padding(.horizontal, min(spacing.l, PinkhaLayout.largeTitleMargin))
                .padding(.top, titleToGrid)
                .padding(.bottom, spacing.m)

                if group.cards.isEmpty {
                    hint("The leaves you open are laid here, next to the one you are reading.")
                } else if found != nil && cards.isEmpty && pinned.isEmpty {
                    hint("No leaf has this in its title.")
                }
            }
            .coordinateSpace(.named(CardsSpace.name))
            .overlay(alignment: .topLeading) { activeOutline(of: group) }
        }
        .scrollPosition(Binding(
            get: { pageScrolls[group.id] ?? ScrollPosition() }, set: { pageScrolls[group.id] = $0 }))
        .onScrollGeometryChange(for: ScrollGeometry.self) { $0 } action: { _, geometry in
            reach.scrolls[group.id] = geometry
        }
        .onScrollPhaseChange { _, phase in
            photographer?.isHeld = phase != .idle
            guard phase == .idle else { return }
            reach.restingScrolls[group.id] = reach.scrolls[group.id].map { $0.contentOffset.y + $0.contentInsets.top }
            photograph()
        }
        // A page two groups away is no longer drawn, and comes back new.
        .onAppear {
            guard let left = reach.restingScrolls[group.id] else { return }
            var position = pageScrolls[group.id] ?? ScrollPosition()
            position.scrollTo(y: left)
            pageScrolls[group.id] = position
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { reach.viewports[group.id] = $0 }
    }

    private func hint(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.pinkha(.callout))
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .padding(.horizontal, spacing.xxl)
            .padding(.top, spacing.s)
    }

    private func groupTitle(_ group: RecentGroupFfi, isCurrent: Bool) -> some View {
        HStack(spacing: spacing.s) {
            Group {
                if isRenamingGroup && isCurrent {
                    TextField("Group name", text: $renamedGroupName, selection: $renameSelection)
                        .focused($isTitleFocused)
                        .submitLabel(.done)
                        .onSubmit(commitRenaming)
                } else {
                    Text(verbatim: group.title)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("group-title")
                        .onTapGesture { if isCurrent { startRenaming() } }
                }
            }
            .font(.pinkha(.largeTitle).bold())
            .foregroundStyle(.primary)
            if let selection, !selection.isEmpty, isCurrent { selectionCount(selection.count) }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, PinkhaLayout.largeTitleMargin)
    }

    /// Next to the name rather than at a fixed distance: a group is called
    /// what its reader wants, at the size he reads.
    private func selectionCount(_ count: Int) -> some View {
        Text("\(count) leaves selected")
            .font(.pinkha(.body).weight(.medium))
            .dynamicTypeSize(...Self.largestTextInBars)
            .foregroundStyle(.primary)
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, spacing.m)
            // Takes no height: the grid stays where it was.
            .frame(height: 0)
            .background { Capsule().fill(.clear).frame(height: 32).pinkhaGlassPlate(in: Capsule()) }
            .transition(.opacity.combined(with: .scale(scale: 0.9)))
            .accessibilityIdentifier("selection-count")
    }

    private func pinnedRow(_ pinned: [RecentCardFfi], of group: RecentGroupFfi) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: spacing.s) {
                ForEach(pinned, id: \.id) { card in
                    PinnedCard(
                        card: card, isSelected: selection.map { $0.contains(card.id) },
                        isActive: group.activeCardId == card.id, open: { tapped(card) })
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                        reach.frames[card.id] = $0
                    }
                    .contextMenu { if selection == nil { MenuItems(actions: cardActions(card)) } }
                    .modifier(CardActionsForVoiceOver(actions: selection == nil ? cardActions(card) : []))
                    .transition(.scale(scale: 0.8).combined(with: .opacity))
                }
            }
            .padding(.horizontal, spacing.l)
            .padding(.top, spacing.s)
        }
        .scrollIndicators(.hidden)
    }

    /// The frame of the card being read, on its way from one card to the next
    /// instead of going out here and lighting up there. Once there, it is the
    /// card's own.
    @ViewBuilder
    private func activeOutline(of group: RecentGroupFfi) -> some View {
        let _ = activePlace
        if selection == nil, let active = group.activeCardId, dragging != active,
           shown(group).contains(where: { $0.id == active && !$0.isPinned }), let frame = reach.places[active] {
            let isTravelling = outlineDestination == active
            ReadingOutline()
                .frame(width: frame.width, height: frame.width / RecentCardView.pageRatio)
                .offset(x: frame.minX, y: frame.minY)
                .animation(reduceMotion ? nil : PinkhaMotion.glide, value: active)
                .opacity(isTravelling ? 1 : 0)
                .animation(nil, value: isTravelling)
                .onChange(of: active) { _, destination in sendOutline(to: destination) }
                .accessibilityHidden(true)
        }
    }

    private func sendOutline(to card: String) {
        guard !reduceMotion else { return }
        outlineDestination = card
        Task { @MainActor in
            // The spring goes past its card and comes back: let it settle.
            try? await Task.sleep(for: .milliseconds(900))
            if outlineDestination == card { outlineDestination = nil }
        }
    }

    private func cell(_ card: RecentCardFfi, in group: RecentGroupFfi) -> some View {
        let view = RecentCardView(
            card: card, isSelected: selection.map { $0.contains(card.id) },
            open: { tapped(card) }, close: { close([card.id]) },
            actions: selection == nil ? voiceOverActions(card) : [],
            lift: { isLifted in lifted = isLifted ? card.id : (lifted == card.id ? nil : lifted) },
            titleLanding: landing?.card == card.id ? landing?.from : nil,
            isActive: group.activeCardId == card.id, showsActive: selection == nil,
            isOutlineArriving: outlineDestination == card.id,
            isHeld: dragging == card.id || raisedByMenu == card.id, isTitleHidden: dragging == card.id && !isHeldCardDropped,
            reopenings: recents.reopenings)
        return CardHost(
            card: card.id, canDrag: canReorder,
            image: { liftImage(of: card) },
            menu: { selection == nil ? UIMenu.of(cardActions(card)) : nil },
            menuRaised: { isRaised in
                if isRaised { raisedByMenu = card.id } else if raisedByMenu == card.id { raisedByMenu = nil }
            },
            lifted: { touch in
                guard let center = faceCenter(of: card.id) else { return }
                reach.grab = CGSize(width: center.x - touch.x, height: center.y - touch.y)
            },
            began: { beginDragging(card.id) },
            ended: { endDragging(of: card.id) },
            slotCenter: { faceCenter(of: card.id) }
        ) {
            // In a stack: an environment set on the very root of a hosted view
            // takes its accessibility away, and VoiceOver finds no card.
            ZStack { view.environment(\.self, environment) }
        }
        .zIndex(lifted == card.id ? 1 : 0)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { reach.frames[card.id] = $0 }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(CardsSpace.name)) } action: {
            reach.places[card.id] = $0
            if group.activeCardId == card.id { activePlace = $0 }
        }
        .onAppear { reach.visible.insert(card.id) }
        .onDisappear { reach.visible.remove(card.id) }
        .transition(.asymmetric(
            insertion: .scale(scale: 0.92).combined(with: .opacity),
            removal: .offset(x: reduceMotion ? 0 : -RecentCardView.flight).combined(with: .opacity)))
    }

    // MARK: - Renaming in place

    func startRenaming() {
        guard !recents.current.isMain, selection == nil else { return }
        renamedGroupName = recents.current.name
        renameSelection = TextSelection(range: renamedGroupName.startIndex..<renamedGroupName.endIndex)
        withAnimation(settling) { isRenamingGroup = true }
        Task { @MainActor in isTitleFocused = true }
    }

    func commitRenaming() {
        recents.rename(group: recents.current.id, to: renamedGroupName)
        endRenaming()
    }

    func endRenaming() {
        isTitleFocused = false
        withAnimation(settling) { isRenamingGroup = false }
    }

    private func createGroup() {
        let name = newGroupName
        newGroupName = ""
        let groupsBefore = recents.groups.count
        withAnimation(settling) {
            switch newGroupTakes {
            case .nothing: recents.addGroup(named: name)
            case .moving(let cards): tell(recents.addGroup(named: name, moving: cards))
            case .duplicating(let card):
                recents.addGroup(named: name, duplicating: card)
                // A blank name makes no group: nothing to say then.
                if recents.groups.count > groupsBefore, let made = recents.groups.last {
                    tellAdded(to: made.title)
                }
            }
        }
        if case .moving = newGroupTakes { selection = nil }
        newGroupTakes = .nothing
    }

    // MARK: - Search

    func openSearch() {
        isSearching = true
        withAnimation(reduceMotion ? nil : .easeIn(duration: 0.12)) { areTopButtonsAway = true }
    }

    private func closeSearch() {
        isQueryFocused = false
        withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0)) {
            isSearching = false
            query = ""
            found = nil
        }
        withAnimation(reduceMotion ? nil : .spring(duration: 0.3, bounce: 0.15)) { areTopButtonsAway = false }
    }
}

enum CardsSpace { static let name = "recents-cards" }

extension RecentGroupFfi {
    /// The main group carries the name of the tab, in the reader's language.
    var title: String { isMain ? String(localized: "Desk") : name }
}

/// What the finger and the screen's own work need of the cards, and nothing
/// draws from.
@MainActor
final class Reach {
    weak var window: UIWindow?
    var frames: [String: CGRect] = [:]
    var places: [String: CGRect] = [:]
    var visible: Set<String> = []
    var swappedAt: ContinuousClock.Instant?
    /// From the finger to the centre of the card it holds.
    var grab: CGSize = .zero
    var finger: CGPoint?
    /// Where the page was when a swipe took it.
    var swipeOrigin: Double = 0
    var scrolls: [String: ScrollGeometry] = [:]
    /// Where the reader left each group.
    var restingScrolls: [String: CGFloat] = [:]
    var viewports: [String: CGRect] = [:]
    var autoscroll: Task<Void, Never>?

    func stopAutoscroll() {
        autoscroll?.cancel()
        autoscroll = nil
        finger = nil
    }
}

private struct WindowReader: UIViewRepresentable {
    let found: @MainActor (UIWindow?) -> Void

    final class Probe: UIView {
        var found: (@MainActor (UIWindow?) -> Void)?
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil { found?(window) }
        }
    }

    func makeUIView(context: Context) -> Probe {
        let probe = Probe()
        probe.isUserInteractionEnabled = false
        probe.found = found
        return probe
    }

    func updateUIView(_ probe: Probe, context: Context) { probe.found = found }
}
