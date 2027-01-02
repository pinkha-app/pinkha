import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaComposer
import LeafFeature
import BookFeature

// ── Tab 1: Library (unified) ──────────────────────────────────────────

/// Home screen for the Library tab — shows leaves and books in a unified list.
/// Creating is the `+` of its bar; imports, trash and backup are in Settings. Sibling files in this shelf own the
/// recent strip (`RecentStrip.swift`) and the list row (`LibraryRow.swift`).
public struct LibraryView: View {
    public init(store: PinkhaStore) {
        self.store = store
    }
    @Bindable public var store: PinkhaStore
    @Environment(Composer.self) var composer
    @Environment(AppSettings.self) var settings
    @Environment(TabManager.self) var tabManager
    @Environment(BriefMessages.self) var messages: BriefMessages?
    /// Programmatic navigation stack so a freshly-created leaf can be
    /// pushed onto the editor right after the create sheet dismisses
    /// — driven by `composer.pendingOpenLeaf`. Must stay `@State` here :
    /// a binding sourced from `Composer` (observation-driven) hits a
    /// SwiftUI bug where `NavigationStack(path: $model.path)` does
    /// not visibly pop when `path.removeAll()` is called from outside.
    /// External mutations route through `Composer.popHomeNotification`.
    @State private var path: [LibraryRoute] = []
    /// The leaf shown in a dialog over the rest (#703).
    @State private var peeked: PeekedPage?
    /// What to open once that dialog is gone.
    @State private var afterPeek: (route: LibraryRoute, mode: PageOpenMode)?
    /// What the creation buttons aimed at under the dialog.
    @State private var contextUnderPeek: Composer.CreationContext = .root
    /// The column a window too narrow for two shows.
    @State private var compactColumn: NavigationSplitViewColumn = .sidebar
    /// The Mac's list and page together, which bounds the list's width.
    @State private var macColumnsWidth: Double = 0
    @State private var listVisibility: NavigationSplitViewVisibility = {
        // A screenshot of the folded list (#636).
        let args = ProcessInfo.processInfo.arguments
        return args.contains("--store-screenshots") && args.contains("--mac-list-hidden") ? .detailOnly : .all
    }()
    /// Shared geometry namespace for the Apple Music / Books-style
    /// zoom transition when a doc card opens. Source views (list
    /// rows, Recent cards) tag themselves with
    /// `.matchedTransitionSource(id:in:)`; the destination LeafView
    /// pairs it with `.navigationTransition(.zoom(sourceID:in:))`.
    @Namespace private var docZoom
    @State var selection = RowSelection()
    @State private var showingBulkDeleteConfirm = false
    /// Doc currently being renamed via the contextMenu — drives the
    /// rename alert and `renameDraft` TextField below.
    @State private var renamingDoc: LeafMetaFfi?
    /// Book staged for the delete confirmation dialog (swipe on a
    /// book row) — the user decides whether its pages go with it.
    @State var pendingBookDeletion: BookMetaFfi?
    @State private var renameDraft: String = ""
    /// Doc currently picked through a "Add to a book" context
    /// menu item — drives the sheet below. `nil` = no sheet shown.
    @State var attachLeafId: String?
    /// Root SHELVES cascade-delete state. Owned at this level (not
    /// inside `ShelvesSectionView`) because `confirmationDialog` can't
    /// present from inside a `Section` — the dialog must sit at the
    /// `List` / `NavigationStack` root to work.
    @State private var pendingShelfDeletion: ShelfMetaFfi?


    /// Sort + group preferences. `@AppStorage` persists them across
    /// launches without an explicit migration — each user setting maps
    /// to one `UserDefaults` key. Defaults mirror the previous implicit
    /// behaviour (most-recently-updated first, no grouping).
    @AppStorage("leaves.sortKey")   var sortKeyRaw: String = SortKey.updatedAt.rawValue
    @AppStorage("leaves.sortAsc")   var sortAscending: Bool = false
    /// The order made by hand in the « All » list (`Arrangement`).
    @AppStorage("leaves.arrangement") var arrangement: String = ""
    @AppStorage("leaves.groupBy")   var groupByRaw: String = GroupBy.none.rawValue
    /// When on, books are hidden from the unified library list.
    /// The dedicated "Bases" tab still surfaces them — this flag only
    /// scopes the Library home view's mixed feed. Off by default.
    @AppStorage("leaves.hideBooks") var hideBooks: Bool = false
    /// Hides the Pinned section of the Library. The leaves stay pinned —
    /// pin order and the "Pinned" sort are kept — and they still appear
    /// in the main list.
    @AppStorage("leaves.hidePinnedSection") var hidePinnedSection: Bool = false
    /// The Pinned section folded down to its title — tap "Pinned" to toggle.
    /// Folding unpins nothing and keeps the order; remembered across launches.
    @AppStorage("leaves.pinnedCollapsed") var pinnedCollapsedStored: Bool = false
    /// What the section renders from. A change that goes through
    /// `@AppStorage` (UserDefaults) can land outside `withAnimation`'s
    /// transaction, so folding snapped instead of animating; this @State
    /// animates, and is mirrored into storage on change.
    /// Seeded from storage at creation, so a folded section does not flash
    /// open on launch.
    @State var pinnedCollapsed: Bool = UserDefaults.standard.bool(forKey: "leaves.pinnedCollapsed")
    /// Sort key for the PINNED section. Defaults to `.manual` so the
    /// drag-and-drop order is honoured ; users can pick any other key
    /// from the menu in the section header to fall back to a
    /// date-driven or alphabetical sort. Persisted independently of
    /// the All section's sort.
    @AppStorage("pinned.sortKey") var pinnedSortKeyRaw: String = PinnedSortKey.manual.rawValue
    /// Ascending vs descending for the PINNED section. Defaults to
    /// `false` (descending) so date-driven sorts surface the newest
    /// first ; Manual ignores this flag.
    @AppStorage("pinned.sortAsc") var pinnedSortAsc: Bool = false
    /// Sort key for the SHELVES section. Same defaults / behaviour as
    /// the PINNED key but with a smaller option set (shelves have no
    /// "Last opened" or "Published" surfaces).
    @AppStorage("shelves.sortKey") var shelvesSortKeyRaw: String = ShelfSortKey.manual.rawValue

    var sortKey: SortKey {
        SortKey(rawValue: sortKeyRaw) ?? .updatedAt
    }
    var groupBy: GroupBy {
        GroupBy(rawValue: groupByRaw) ?? .none
    }
    var pinnedSortKey: PinnedSortKey {
        PinnedSortKey(rawValue: pinnedSortKeyRaw) ?? .manual
    }
    var shelvesSortKey: ShelfSortKey {
        ShelfSortKey(rawValue: shelvesSortKeyRaw) ?? .manual
    }

    /// Sort options for the SHELVES section. Shelves don't have a
    /// "last opened" tracking or a publish date — the option set is
    /// smaller than `PinnedSortKey`. Reused by `ShelfView`'s
    /// sub-shelves section so both surfaces share the same vocabulary.
    public enum ShelfSortKey: String, CaseIterable, Identifiable {
        case manual, name, createdAt, updatedAt
        public var id: String { rawValue }
        public var label: LocalizedStringKey {
            switch self {
            case .manual:    "Manual"
            case .name:      "Name"
            case .createdAt: "Created"
            case .updatedAt: "Updated"
            }
        }
        public var systemImage: String {
            switch self {
            case .manual:    "hand.draw"
            case .name:      "textformat"
            case .createdAt: "calendar.badge.plus"
            case .updatedAt: "calendar"
            }
        }
    }

    enum PinnedSortKey: String, CaseIterable, Identifiable {
        case manual, lastOpened, name, createdAt, updatedAt, publishedAt
        var id: String { rawValue }
        var label: LocalizedStringKey {
            switch self {
            case .manual:      "Manual"
            case .lastOpened:  "Last opened"
            case .name:        "Name"
            case .createdAt:   "Created"
            case .updatedAt:   "Updated"
            case .publishedAt: "Published"
            }
        }
        var systemImage: String {
            switch self {
            case .manual:      "hand.draw"
            case .lastOpened:  "clock"
            case .name:        "textformat"
            case .createdAt:   "calendar.badge.plus"
            case .updatedAt:   "calendar"
            case .publishedAt: "paperplane"
            }
        }
    }

    enum SortKey: String, CaseIterable, Identifiable, SortMenuKey {
        case manual, lastOpened, name, createdAt, updatedAt, publishedAt
        var id: String { rawValue }
        var label: LocalizedStringKey {
            switch self {
            case .manual:      "Manual"
            case .lastOpened:  "Last opened"
            case .name:        "Name"
            case .createdAt:   "Created"
            case .updatedAt:   "Updated"
            case .publishedAt: "Published"
            }
        }
        var systemImage: String {
            switch self {
            case .manual:      "hand.draw"
            case .lastOpened:  "clock"
            case .name:        "textformat"
            case .createdAt:   "calendar.badge.plus"
            case .updatedAt:   "calendar"
            case .publishedAt: "paperplane"
            }
        }
    }

    enum GroupBy: String, CaseIterable, Identifiable {
        case none, lastOpened, name, createdAt, updatedAt, publishedAt
        var id: String { rawValue }
        var label: LocalizedStringKey {
            switch self {
            case .none:        "None"
            case .lastOpened:  "Last opened"
            case .name:        "Name"
            case .createdAt:   "Created"
            case .updatedAt:   "Updated"
            case .publishedAt: "Published"
            }
        }
        var systemImage: String {
            switch self {
            case .none:        "minus.rectangle"
            case .lastOpened:  "clock"
            case .name:        "textformat"
            case .createdAt:   "calendar.badge.plus"
            case .updatedAt:   "calendar"
            case .publishedAt: "paperplane"
            }
        }
    }

    @ViewBuilder
    private var listContent: some View {
        if !recentlyViewedItems.isEmpty {
            Section {
                RecentStrip(
                    items: recentlyViewedItems,
                    api: store.api,
                    zoomNamespace: docZoom,
                    onDisappear: { store.load() },
                    onOpenLeaf: { leafId in
                        if Self.opensBeside { open(.leaf(leafId)) } else { path.append(.leaf(leafId)) }
                    },
                    onOpenBook: Self.opensBeside ? { open(.book($0)) } : nil,
                    onRenameLeaf: { doc in
                        renameDraft = doc.titlePlain
                        renamingDoc = doc
                    },
                    onDeleteLeaf: { doc in
                        store.compost(leaf: doc.id, telling: messages)
                    },
                    onAddToBook: store.books.isEmpty ? nil : { doc in
                        attachLeafId = doc.id
                    },
                    availableShelves: store.listShelves(),
                    onMoveLeafToShelf: { doc, shelfId in
                        withAnimation {
                            store.move(leaf: doc.id, toShelf: shelfId, telling: messages)
                        }
                    },
                    onSetLeafPinned: { doc, pinned in
                        withAnimation {
                            store.setLeafPinned(leafId: doc.id, pinned: pinned)
                        }
                    }
                )
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets())
            } header: {
                SectionHeader(title: "Recent")
            }
        }

        // Pinned section : sits between Recent and Shelves so the
        // user's hand-picked must-keep-around leaves stay above the
        // generic library. Hidden when no leaf is pinned.
        pinnedSection

        if !store.listShelves().isEmpty {
            ShelvesSectionView(store: store, isSelecting: selection.isActive) { shelf in
                pendingShelfDeletion = shelf
            }
        }

        if store.items.isEmpty {
            Section {
                LibraryEmptyState()
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 48)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
        } else {
            if let api = store.api {
                ForEach(groupedItems) { group in
                    groupSection(group, api: api)
                }
            } else {
                Section { ProgressView() }
            }
        }
    }

    /// Toolbar content extracted out of the main `body` because the
    /// nested `ToolbarItem` / `Button` / conditional chains push Swift's
    /// type-checker past its budget on the iOS 26 SDK when inlined.
    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) {
            if !store.items.isEmpty {
                // The Mac's list column is too narrow for the words: « S… », « Te… ».
                SelectionModeButton(
                    selection: $selection)
            }
        }
        ToolbarItem(placement: .topBarTrailing) {
            if !selection.isActive && !store.items.isEmpty {
                sortMenuButton
            }
        }
        ToolbarItem(placement: .topBarTrailing) {
            if selection.isActive {
                DeleteSelectionButton(selection: selection) { showingBulkDeleteConfirm = true }
            } else {
                Button {
                    composer.showingSettings = true
                } label: {
                    Image(systemName: "gear")
                }
                // Settings is neutral chrome — never adopts the
                // accent that the TabView spreads through its env.
                .tint(.primary)
                .accessibilityLabel("Settings")
            }
        }
    }

    /// Single binding for the "Bind to a book" sheet — needs to be a
    /// `Binding<Item?>` so the sheet's `item:` overload fires the
    /// right open/close transitions. Extracted out of body to keep
    /// the chain Swift's type checker can crunch.
    private var attachSheetItemBinding: Binding<BindLeafIdentifier?> {
        Binding(
            get: { attachLeafId.map(BindLeafIdentifier.init) },
            set: { attachLeafId = $0?.id }
        )
    }

    /// The whole List + every chained modifier (style, tint,
    /// environment, navigation title, edge effects, dialogs, toolbar,
    /// sheets, navigationDestination). Inlined this used to blow past
    /// Swift's type-checker budget on iOS 26 SDK — broken out here so
    /// `body` only handles the NavigationStack wrapper and the global
    /// `onChange/onReceive` notifications.
    @ViewBuilder
    private var stackContent: some View {
        PinkhaList(selection: $selection.rows) {
            listContent
        }
        .listStyle(.insetGrouped)
        // Dropped here from a shelf, a leaf leaves it.
        .listTakesLeaves { leafId in
            withAnimation { store.move(leaf: leafId, toShelf: nil, telling: messages) }
        }
        .pinkhaMacListText()
        // Re-tint the List with the accent so the edit-mode
        // selection circles stay readable. Without this they'd
        // inherit the `.tint(.primary)` set just before the rename
        // alert later in the chain and render white.
        .tint(settings.accentColor)
        .environment(\.editMode, $selection.editMode)
        .navigationTitle(greeting)
        .navigationBarTitleDisplayMode(.large)
        .databaseDeleteDialog(pending: $pendingBookDeletion, store: store)
        .shelfDeleteDialog(pending: $pendingShelfDeletion, store: store)
        .toolbar { toolbarContent }
        .floatingAction(isShown: !selection.isActive) { CreationMenu() }
        // Settings is presented by ContentView (`composer.showingSettings`),
        // so that ⌘, opens it from any section.
        //
        // Ouverture déterministe pour les tests UI : atteindre les réglages
        // demanderait sinon de traverser un menu déroulant, notoirement
        // instable sur simulateur.
        // `.task` et non `.onAppear` : muter un état de présentation pendant
        // la première passe de mise en page rouvre la récursion de mise à
        // jour documentée plus haut dans ce fichier. `.task` s'exécute sur un
        // tour de boucle neuf, une fois la vue posée.
        .task {
            if ProcessInfo.processInfo.arguments.contains("--ui-test-settings") {
                composer.showingSettings = true
            }
        }
        // Surfaced from the "Add to a book" long-press menu on leaf
        // rows / recents — files the existing doc as a row of the
        // picked book with the title pre-seeded.
        .sheet(item: attachSheetItemBinding) { wrapper in
            BindLeafToBookSheet(leafId: wrapper.id)
                .environment(messages)
                .environment(store)
                .presentationDetents([.large])
        }
        .deleteSelectionDialog(isPresented: $showingBulkDeleteConfirm, count: selection.ids.count,
                               delete: deleteSelected)
    }

    /// Single typed destination for both leaves and shelves so
    /// every drill-in goes through `path` — previously shelves
    /// were closure-pushed, which broke the swipe-back from a
    /// leaf created inside a shelf (the system would rebuild the
    /// stack to honour the path and drop the closure-pushed
    /// shelf). Switch on the case to pick the right destination.
    @ViewBuilder
    private func destination(for route: LibraryRoute) -> some View {
        switch route {
        case .leaf(let leafId):
            if let api = store.api {
                // Home, recents, shelves, deep links and the tab
                // switcher all land here: a leaf of a book pages.
                OpenedLeaf(leafId: leafId, api: api, onDisappear: store.load)
                    .navigationTransition(.zoom(sourceID: leafId, in: docZoom))
            }
        case .book(let bookId):
            if let api = store.api {
                BookView(bookId: bookId, api: api, onDisappear: store.load)
                    .navigationTransition(.zoom(sourceID: bookId, in: docZoom))
            }
        case .shelf(let shelfId):
            if let shelf = store.listShelves().first(where: { $0.id == shelfId }) {
                ShelfView(store: store, shelf: shelf)
                    .navigationTransition(.zoom(sourceID: shelfId, in: docZoom))
            }
        }
    }

    /// iPhone: one stack, as before. iPad and Mac: the list beside what it
    /// opened (`NavigationSplitView`). A row of the list sets the detail
    /// column's stack (`RouteLink`); a link inside the detail pushes onto it — so `path`
    /// keeps meaning « what is open », and everything that writes it
    /// (`pendingOpenLeaf`, the switcher, the breadcrumbs) works unchanged.
    /// A narrow iPad window folds the two columns back into one stack.
    ///
    /// The idiom never changes while the app runs: this branch is taken once.
    @ViewBuilder
    private var navigationRoot: some View {
        if !Self.opensBeside {
            NavigationStack(path: $path) {
                stackContent
                    .macShowSidebarButton()
                    .navigationDestination(for: LibraryRoute.self, destination: destination(for:))
            }
            .environment(\.shelfSpringLoader, pushShelf)
            .environment(\.leaveWithLeaf, popShelf)
        } else if Platform.isMac {
            // Not `NavigationSplitView`: the Mac draws its first column as a
            // sidebar, which strips the iPhone's cards off the list.
            HStack(spacing: 0) {
                if listVisibility != .detailOnly {
                    ResizableListColumn(sharedWidth: macColumnsWidth) { NavigationStack { listColumn } }
                        .transition(.move(edge: .leading))
                }
                detailColumn
            }
            .onGeometryChange(for: Double.self) { $0.size.width } action: { macColumnsWidth = $0 }
        } else {
            NavigationSplitView(columnVisibility: $listVisibility, preferredCompactColumn: $compactColumn) {
                listColumn
                    .environment(\.keepsRowCards, true)
                    .navigationSplitViewColumnWidth(min: 300, ideal: 380, max: 520)
                    .containerBackground(Color.pinkhaSurface, for: .navigationSplitView)
            } detail: {
                detailColumn
                    // Else the band under the status bar stays white on parchment.
                    .containerBackground(Color.pinkhaSurface, for: .navigationSplitView)
            }
            // Held upright, an iPad hides the list by itself, and the app opened
            // on an empty page.
            .navigationSplitViewStyle(.balanced)
        }
    }

    private func pushShelf(_ id: String) {
        guard path.last != .shelf(id) else { return }
        path.append(.shelf(id))
    }

    private func popShelf() {
        if case .shelf = path.last { path.removeLast() }
    }

    private var listColumn: some View {
        stackContent
            // While rows are being selected, a tap is the list's.
            .environment(\.routeOpener, selection.isActive ? nil : RouteOpener(current: path.first, open: open(_:as:)))
            .environment(\.shelfSpringLoader) { open(.shelf($0)) }
            .modifier(MacListToggle(visibility: $listVisibility, column: .list))
    }

    private var detailColumn: some View {
        NavigationStack(path: $path) {
            // The creation buttons go over the wide column, where
            // they have room; the pages it opens carry their own.
            LibraryDetailPlaceholder()
                .macCreationToolbar()
                .modifier(MacListToggle(visibility: $listVisibility, column: .detail))
                .navigationDestination(for: LibraryRoute.self) { route in
                    destination(for: route)
                        .modifier(MacListToggle(visibility: $listVisibility, column: .detail))
                        .toolbar { openModeItem(for: route, current: composer.pageFillsWindow ? .full : .side) }
                        // On the Mac the list stays beside the page:
                        // a « back » to the empty placeholder means
                        // nothing. Deeper pages keep theirs. A narrow
                        // iPad folds into one stack and needs it.
                        .navigationBarBackButtonHidden(
                            UIDevice.current.userInterfaceIdiom == .mac && path.count <= 1)
                }
        }
        .environment(\.shelfSpringLoader, pushShelf)
        // The first page of the column has nothing behind it.
        .environment(\.leaveWithLeaf, path.count > 1 ? popShelf : nil)
    }

    /// The iPad and the Mac: what the list opens stands beside it.
    private static var opensBeside: Bool { UIDevice.current.userInterfaceIdiom != .phone }

    /// Opens a page from the list that stands beside it. Only a leaf has
    /// more than one way to open, and only on the Mac.
    private func open(_ route: LibraryRoute, as asked: PageOpenMode? = nil) {
        let mode = isLeafOnMac(route) ? asked ?? settings.pageOpenMode : .side
        // Its page puts the creation context back to the root as it leaves: what
        // comes next opens after it, or the word buttons come back cut.
        if peeked != nil {
            if mode != .center || peeked?.route != route {
                afterPeek = (route, mode)
                peeked = nil
            }
            return
        }
        Task { @MainActor in
            if mode == .center {
                // One editor for a leaf at a time.
                if path.contains(route) { await clear() }
                fillWindow(false)
                contextUnderPeek = composer.currentContext
                peeked = PeekedPage(route: route)
                return
            }
            if path.first == route && path.count > 1 { await clear() }
            if path.first != route { show([route]) }
            fillWindow(mode == .full)
            compactColumn = .detail
        }
    }

    private func peekDismissed() {
        composer.currentContext = contextUnderPeek
        guard let next = afterPeek else { return }
        afterPeek = nil
        open(next.route, as: next.mode)
    }

    private func isLeafOnMac(_ route: LibraryRoute) -> Bool {
        guard UIDevice.current.userInterfaceIdiom == .mac, case .leaf = route else { return false }
        return true
    }

    private func fillWindow(_ fills: Bool) {
        guard composer.pageFillsWindow != fills else { return }
        composer.pageFillsWindow = fills
        withAnimation { listVisibility = fills ? .detailOnly : .all }
    }

    /// The button on an open leaf that switches between the three ways.
    @ToolbarContentBuilder
    private func openModeItem(for route: LibraryRoute, current: PageOpenMode) -> some ToolbarContent {
        if isLeafOnMac(route) {
            ToolbarItem(placement: .topBarLeading) {
                Menu {
                    ForEach(PageOpenMode.allCases) { mode in
                        Toggle(isOn: Binding(get: { mode == current }, set: { _ in open(route, as: mode) })) {
                            Label(mode.label, systemImage: mode.symbol)
                        }
                    }
                } label: {
                    Label("Open As", systemImage: current.symbol)
                }
                .tint(.primary)
            }
        }
    }

    private func centerPeek(_ page: PeekedPage) -> some View {
        NavigationStack {
            destination(for: page.route)
                .toolbar {
                    ToolbarItem(placement: .topBarLeading) {
                        Button(role: .close) { peeked = nil }.macGlassButton()
                    }
                    openModeItem(for: page.route, current: .center)
                }
        }
        .environment(store)
        .environment(composer)
        .environment(settings)
        .environment(tabManager)
        .pinkhaMacPageSheet()
    }

    private func show(_ routes: [LibraryRoute]) {
        var unseen = Transaction()
        unseen.disablesAnimations = true
        withTransaction(unseen) { path = routes }
    }

    /// Takes the open pages out before a leaf is opened in their place.
    ///
    /// `path` says which leaf a page was opened with, not which one it shows:
    /// its pages turn, and a sub-page covers it, without the path knowing. A
    /// leaf put in where it already was would change nothing on screen.
    private func clear(downTo pages: [LibraryRoute] = []) async {
        guard path != pages else { return }
        show(pages)
        try? await Task.sleep(for: .milliseconds(50))
    }

    /// Takes off the page a double tap pushed twice, once both are in.
    ///
    /// Refusing it in the path's binding was not enough: the path then stays
    /// what it was, SwiftUI sees no change, and its stack keeps both pages.
    private func dropRepeats() async {
        guard path != path.withoutRepeats else { return }
        try? await Task.sleep(for: .milliseconds(600))
        guard !Task.isCancelled else { return }
        var unseen = Transaction()
        unseen.disablesAnimations = true
        withTransaction(unseen) { path = path.withoutRepeats }
    }

    public var body: some View {
        navigationRoot
        .sheet(item: $peeked, onDismiss: peekDismissed, content: centerPeek)
        .onChange(of: listVisibility) { _, visibility in
            // The list's button brings the window back to its three columns.
            if visibility != .detailOnly { composer.pageFillsWindow = false }
        }
        .onChange(of: path.isEmpty) { _, isEmpty in
            if isEmpty { fillWindow(false) }
        }
        .task(id: path) { await dropRepeats() }
        .onChange(of: composer.pendingOpenLeaf) { _, newValue in
            // Wait for the create sheet to finish dismissing before
            // pushing, otherwise SwiftUI can race the path update
            // against the sheet's exit transition and drop the push.
            guard let leafId = newValue else { return }
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(250))
                if path.last == .leaf(leafId) { await clear(downTo: path.dropLast()) }
                path.append(.leaf(leafId))
                composer.pendingOpenLeaf = nil
            }
        }
        // Not the wait above: no sheet is leaving, and a card is already
        // growing over what happens here.
        .onChange(of: composer.pendingLanding) { _, leafId in
            guard let leafId else { return }
            Task { @MainActor in
                await clear()
                show([.leaf(leafId)])
                composer.pendingLanding = nil
            }
        }
        .onChange(of: validPathKey) { _, _ in pruneStalePath() }
        .onReceive(NotificationCenter.default.publisher(
            for: Composer.popHomeNotification)) { _ in
            // Recents asks for the home. Direct @State mutation actually pops the
            // NavigationStack (a $model.path binding wouldn't).
            path.removeAll()
        }
        .onReceive(NotificationCenter.default.publisher(
            for: Composer.popToDocNotification)) { note in
            // LeafView breadcrumb tapped an ancestor — truncate
            // the NavStack path to keep entries up to (and including)
            // that doc, popping every descendant in one go.
            guard let target = note.userInfo?["leafId"] as? String,
                  let idx = path.firstIndex(of: .leaf(target)) else { return }
            path = Array(path.prefix(idx + 1))
        }
        .onChange(of: path) { oldPath, newPath in
            // Mark every newly-pushed leaf as open.
            // We do it here (in response to an explicit path change),
            // NOT inside the NavigationLink destination — that closure
            // is re-evaluated every time SwiftUI re-renders the body,
            // which would re-add leaves just closed. Shelves don't have a tab representation, so
            // we skip them.
            if let api = store.api {
                for route in newPath where !oldPath.contains(route) {
                    if case .leaf(let leafId) = route {
                        tabManager.markOpened(leafId: leafId, api: api)
                    }
                }
            }
            // When the user pops back to the home, drop any selection
            // SwiftUI's List might have carried over from the programmatic
            // push — otherwise the row that was just navigated to stays
            // visually "focused" (lighter background) until the next
            // unrelated tap.
            if newPath.isEmpty && !selection.isActive && !selection.ids.isEmpty {
                selection.ids.removeAll()
            }
        }
        // Rename alert — native iOS style. `.tint(.primary)` is
        // placed AFTER the `.alert` modifier so it wraps the alert
        // (env modifiers in SwiftUI flow downward to attached
        // overlays). Buttons read `.primary` instead of the
        // TabView's accent.
        .alert("Rename leaf", isPresented: renamingBinding) {
            TextField("Title", text: $renameDraft)
            Button("Rename") { commitRename() }
            Button("Cancel", role: .cancel) { renamingDoc = nil }
        }
        .tint(.primary)
        // Belt-and-braces: clear any lingering selection every time
        // the home reappears (covers pops, tab switches, sheet
        // dismissals). The onChange above only fires when `path`
        // transitions; this catches the cases where SwiftUI rebuilt
        // the home with a non-empty selection already.
        .task {
            if !selection.isActive && !selection.ids.isEmpty {
                selection.ids.removeAll()
            }
        }
    }

    /// Bulk delete every selected library item. Routes leaves through
    /// `store.delete(id:)` and books through `deleteBook(id:)`
    /// so each goes via its proper SQLite soft-delete path.
    ///
    /// Important : selection is cleared BEFORE we mutate the store.
    /// UICollectionView (under SwiftUI's List) refuses to coalesce an
    /// update where the selection set still references rows that just
    /// disappeared — that's the `NSInternalInconsistencyException` we
    /// saw on Sentry (APPLE-IOS-8). Clearing first lets the diff
    /// settle on the store changes alone.
    /// Recent strip items, ordered by **last-opened** (MRU), not by
    /// `updatedAt`. Reads from `tabManager.recentlyViewed` (kept up to
    /// date in `markOpened`) and resolves each id against the live
    /// store metadata. Deleted docs naturally drop out of the strip.
    /// Capped at the user's recent-count setting.
    /// The Pinned section shows when something is pinned and the user has
    /// not hidden it from the Show menu.
    static func showsPinnedSection(hasPinned: Bool, hiddenByUser: Bool) -> Bool {
        hasPinned && !hiddenByUser
    }

    /// The PINNED section, extracted out of `listContent` because the
    /// inline expression became too complex for the SwiftUI type
    /// checker once the section gained its own sort menu and
    /// conditional `.onMove`. `EmptyView()` when nothing's pinned —
    /// `@ViewBuilder` flattens it cleanly.
    @ViewBuilder
    private var pinnedSection: some View {
        if Self.showsPinnedSection(hasPinned: !sortedPinnedLeaves.isEmpty,
                                   hiddenByUser: hidePinnedSection),
           store.api != nil {
            Section {
                if !pinnedCollapsed {
                ForEach(sortedPinnedLeaves, id: \.id) { doc in
                    RouteLink(route: .leaf(doc.id), isCard: true) {
                        LibraryRow(item: .leaf(doc), store: store, style: .card)
                    }
                    .matchedTransitionSource(id: doc.id, in: docZoom)
                    .leafContextMenu(
                        doc: doc,
                        store: store,
                        onRename: {
                            renameDraft = doc.titlePlain
                            renamingDoc = doc
                        },
                        onAttachToBook: {
                            attachLeafId = doc.id
                        }
                    )
                }
                .onMove(perform: pinnedMoveHandler)
                }
            } header: {
                pinnedSectionHeader
            }
            .onChange(of: pinnedCollapsed) { _, folded in pinnedCollapsedStored = folded }
            // Written by another device's mirror.
            .onChange(of: pinnedCollapsedStored) { _, folded in pinnedCollapsed = folded }
        }
    }

    /// Pinned leaves sorted by the active `pinnedSortKey`. Defaults
    /// to `.manual` which preserves the drag-and-drop order stored on
    /// `LeafMeta.manualOrder`. Other modes (`updatedAt`, `createdAt`,
    /// etc.) re-sort the same set on top of `store.pinnedLeaves` —
    /// the manual indexes stay persisted so switching back to Manual
    /// returns to the previous arrangement.
    private var sortedPinnedLeaves: [LeafMetaFfi] {
        let pinned = store.pinnedLeaves
        let base: [LeafMetaFfi]
        switch pinnedSortKey {
        case .manual:
            // Manual ignores asc/desc — the user's hand-arranged order
            // already encodes their preference. Toggling asc/desc
            // would silently reverse the array, which is surprising.
            return pinned
        case .lastOpened:
            let openOrder = tabManager.recentlyViewed
            let opened = openOrder.compactMap { id in pinned.first { $0.id == id } }
            let unopened = pinned.filter { p in !openOrder.contains(p.id) }
            base = opened + unopened
        case .name:
            base = pinned.sorted { $0.titlePlain.localizedCaseInsensitiveCompare($1.titlePlain) == .orderedAscending }
        case .createdAt:
            base = pinned.sorted { $0.createdAt > $1.createdAt }
        case .updatedAt:
            base = pinned.sorted { $0.updatedAt > $1.updatedAt }
        case .publishedAt:
            base = pinned.sorted { p1, p2 in
                let a = p1.publishedAt.isEmpty ? p1.createdAt : p1.publishedAt
                let b = p2.publishedAt.isEmpty ? p2.createdAt : p2.publishedAt
                return a > b
            }
        }
        // Default of each `base` is the descending / natural order ;
        // asc reverses for the user.
        return pinnedSortAsc ? base.reversed() : base
    }

    /// Reorder handler for the PINNED `.onMove`. Captures the new
    /// arrangement and persists it as the manual order, which becomes the
    /// sort (#783).
    private func movePinned(_ source: IndexSet, _ destination: Int) {
        var ids = sortedPinnedLeaves.map(\.id)
        ids.move(fromOffsets: source, toOffset: destination)
        store.setLeavesManualOrder(orderedIds: ids)
        pinnedSortKeyRaw = PinnedSortKey.manual.rawValue
    }

    /// No handles on a sorted list while leaves are being ticked.
    /// SwiftUI's `.onMove(perform:)` takes an optional closure ; when
    /// it's `nil` the system hides the reorder handle automatically.
    /// Extracted out of the call site so the inline ternary doesn't
    /// blow past Swift's type-check budget for the whole expression.
    private var pinnedMoveHandler: ((IndexSet, Int) -> Void)? {
        guard pinnedSortKey == .manual || !selection.isActive else { return nil }
        return { source, destination in
            movePinned(source, destination)
        }
    }

    /// Section header for PINNED with a trailing `arrow.up.arrow.down`
    /// menu — same affordance as the toolbar sort picker, scoped to
    /// the pinned set only. Tapping picks a sort mode ; the current
    /// mode is marked with a checkmark.
    private var pinnedSectionHeader: some View {
        HStack {
            Button {
                Haptic.tap()
                withAnimation(.smooth(duration: 0.35)) { pinnedCollapsed.toggle() }
            } label: {
                HStack(spacing: 6) {
                    SectionHeader(title: "Pinned")
                    Image(systemName: "chevron.right")
                        .font(.pinkha(.caption).weight(.semibold))
                        .foregroundStyle(.secondary)
                        .rotationEffect(.degrees(pinnedCollapsed ? 0 : 90))
                    if pinnedCollapsed {
                        Text("\(sortedPinnedLeaves.count)")
                            .font(.pinkha(.caption).weight(.semibold))
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaRowPress)
            .pinkhaHoverControl()
            .accessibilityLabel(Text("Pinned"))
            .accessibilityValue(pinnedCollapsed ? Text("Collapsed") : Text("Expanded"))
            .accessibilityHint(Text("Shows or hides the pinned leaves"))
            Spacer()
            if !pinnedCollapsed {
            Menu {
                Section("Sort by") {
                    ForEach(PinnedSortKey.allCases) { key in
                        MenuChoice(isSelected: pinnedSortKey == key) {
                            pinnedSortKeyRaw = key.rawValue
                        } label: {
                            pickerOption(
                                label: key.label,
                                systemImage: key.systemImage,
                                isSelected: pinnedSortKey == key
                            )
                        }
                        .tint(.primary)
                    }
                }
                // Order picker — hidden when Manual is active, because
                // the manual arrangement already encodes the user's
                // direction and a silent reverse would be surprising.
                if pinnedSortKey != .manual {
                    Section("Order") {
                        MenuChoice(isSelected: pinnedSortAsc) { pinnedSortAsc = true } label: {
                            pickerOption(label: "Ascending",
                                         systemImage: "arrow.up",
                                         isSelected: pinnedSortAsc)
                        }
                        .tint(.primary)
                        MenuChoice(isSelected: !pinnedSortAsc) { pinnedSortAsc = false } label: {
                            pickerOption(label: "Descending",
                                         systemImage: "arrow.down",
                                         isSelected: !pinnedSortAsc)
                        }
                        .tint(.primary)
                    }
                }
            } label: {
                SortMenuIcon(isSorted: pinnedSortKey != .manual, in: .sectionHeader)
                    .font(.pinkha(.body))
                    .foregroundStyle(.secondary)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .pinkhaHoverControl(cornerRadius: 14, outset: 5)
            }
        }
    }

    private var recentlyViewedItems: [WorkspaceItem] {
        // Lookup against `allItems` (every leaf, including those filed
        // inside a shelf) rather than `items` (root only) — Recent
        // should surface activity regardless of where the user filed
        // the leaf.
        let byId = Dictionary(uniqueKeysWithValues: store.allItems.map { ($0.id, $0) })
        return tabManager.recentlyViewed
            .compactMap { byId[$0] }
            .prefix(settings.recentCount)
            .map { $0 }
    }

    /// Stringified snapshot of the two upstream collections that gate
    /// path validity. Used as the single `.onChange` trigger to avoid
    /// the "compiler unable to type-check in reasonable time" wall
    /// that two separate `.onChange` modifiers in the body hit.
    private var validPathKey: String {
        let docs = store.allLeaves.map(\.id).joined(separator: ",")
        let shvs = store.shelves.map(\.id).joined(separator: ",")
        let tabs = tabManager.openTabs.map(\.leafId).joined(separator: ",")
        let books = store.books.map(\.id).joined(separator: ",")
        return "\(docs)|\(shvs)|\(tabs)|\(books)"
    }

    /// Drops any leaf or shelf on the nav stack that's either been
    /// deleted from the store (bulk Delete All / Empty Trash) or
    /// closed from Recents.
    /// Without this the user stays on a destination for an entity they
    /// just declared gone — leaves render as a blank "Untitled" because
    /// the VM's `load` has nothing to fetch ; shelves throw the
    /// `first(where:)` lookup in `.navigationDestination`.
    private func pruneStalePath() {
        // `allLeaves` (every leaf, including shelf-filed) so children
        // pushed from a shelf aren't pruned the second their shelf is
        // mounted on the stack — those are still valid pages.
        let docs = Set(store.allLeaves.map(\.id))
        let shvs = Set(store.shelves.map(\.id))
        let books = Set(store.books.map(\.id))
        let tabs = Set(tabManager.openTabs.map(\.leafId))
        if case .leaf(let id) = peeked?.route, !docs.contains(id) { peeked = nil }
        path = path.filter { route in
            switch route {
            case .leaf(let id):  return docs.contains(id) && tabs.contains(id)
            case .shelf(let id): return shvs.contains(id)
            case .book(let id):  return books.contains(id)
            }
        }
    }

    /// Binding for the rename alert's `isPresented` — extracted out
    /// of the body chain because the inline `Binding(get:set:)` plus
    /// the rename closure pushed the SwiftUI type-checker over its
    /// budget after the `LibraryRoute` refactor widened the path type.
    private var renamingBinding: Binding<Bool> {
        Binding(
            get: { renamingDoc != nil },
            set: { if !$0 { renamingDoc = nil } }
        )
    }

    /// Commits the in-flight rename draft. Same reason as the binding
    /// above — pulled out to keep the alert's button closure trivial.
    private func commitRename() {
        defer { renamingDoc = nil }
        guard let doc = renamingDoc else { return }
        let trimmed = renameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        store.renameLeaf(id: doc.id, newTitle: trimmed)
    }

    private func deleteSelected() {
        let toDelete = store.items.filter { selection.ids.contains($0.id) }
        withAnimation(.easeInOut(duration: 0.2)) {
            selection.leave()
        }
        // One FFI call for the whole selection. Looping here meant a full
        // library reload per item — the list visibly stuttered its way
        // through a large selection.
        var leafIds: [String] = []
        var bookIds: [String] = []
        for item in toDelete {
            switch item {
            case .leaf(let d):  leafIds.append(d.id)
            case .book(let db): bookIds.append(db.id)
            }
        }
        store.deleteItems(leafIds: leafIds, bookIds: bookIds)
    }

    // ── Helpers ───────────────────────────────────────────────────────────────

    @ViewBuilder
    func itemRow(_ item: WorkspaceItem, api: PinkhaApi) -> some View {
        switch item {
        case .leaf(let doc):
            RouteLink(route: .leaf(doc.id)) {
                LibraryRow(item: item, displayDateIso: displayDate(for: item), store: store)
            }
            .matchedTransitionSource(id: doc.id, in: docZoom)
            // Apple-Music-style long-press : the row floats as a
            // detached card preview, with the full leaf actions
            // (Rename / Pin / Add to a book / Move to shelf… / Delete)
            // underneath. Same menu lives in `ShelfView`'s leaf rows
            // and the Pinned section — `LeafContextMenuContent` is
            // the single source of truth.
            .leafContextMenu(
                doc: doc,
                store: store,
                onRename: {
                    renameDraft = doc.titlePlain
                    renamingDoc = doc
                },
                onAttachToBook: { attachLeafId = doc.id }
            )
        case .book(let db):
            if Self.opensBeside {
                RouteLink(route: .book(db.id)) {
                    LibraryRow(item: item, displayDateIso: displayDate(for: item), store: store)
                }
            } else {
                NavigationLink(destination: BookView(bookId: db.id, api: api,
                                                        onDisappear: store.load)) {
                    LibraryRow(item: item, displayDateIso: displayDate(for: item), store: store)
                        .pinkhaListRowPress()
                }
            }
        }
    }

    /// Returns a greeting adapted to the time of day. Returns
    /// `LocalizedStringKey` (not `String`) so `.navigationTitle(_:)`
    /// picks the localized overload — a raw `String` would render
    /// verbatim and skip the catalog lookup.
    private var greeting: LocalizedStringKey {
        // The store pictures all show 9:41.
        let isStorePicture = ProcessInfo.processInfo.arguments.contains("--store-screenshots")
        let h = isStorePicture ? 9 : Calendar.current.component(.hour, from: .now)
        switch h {
        case 5..<12: return "Good morning."
        case 12..<18: return "Good afternoon."
        default:      return "Good evening."
        }
    }
}

/// A page shown in a dialog over the rest.
private struct PeekedPage: Identifiable {
    let route: LibraryRoute
    var id: LibraryRoute { route }
}

/// The Mac's button that folds the list column (#636). The system's toggle
/// wears the same sidebar icon as the button that folds the app's own
/// sidebar, beside it; this one shows a panel with its rows (Gloire's choice,
/// 2026-12-31), for the list it folds.
///
/// It sits where the system's did: over the list while the list shows,
/// over the page once it is folded, so it is always there to bring it back.
/// The iPad keeps the system's toggle.
private struct MacListToggle: ViewModifier {
    enum Column { case list, detail }

    @Binding var visibility: NavigationSplitViewVisibility
    let column: Column

    private var isListHidden: Bool { visibility == .detailOnly }

    // Typed: a bare ternary of literals may resolve to `String`, which no
    // catalogue translates.
    private var title: LocalizedStringKey { isListHidden ? "Show List" : "Hide List" }

    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            content
                .macShowSidebarButton(isShown: column == .list || isListHidden)
                .toolbar(removing: column == .list ? .sidebarToggle : nil)
                .toolbar {
                    if column == .list {
                        ToolbarItem(placement: .topBarTrailing) { toggle }
                    } else if isListHidden {
                        ToolbarItem(placement: .topBarLeading) { toggle }
                    }
                }
        } else {
            content
        }
    }

    private var toggle: some View {
        Button {
            withAnimation { visibility = isListHidden ? .all : .detailOnly }
        } label: {
            Label(title, systemImage: "sidebar.squares.leading")
        }
        .help(title)
    }
}
