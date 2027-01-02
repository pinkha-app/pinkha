import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaComposer
import LeafFeature

// ── Shelf content view ───────────────────────────────────────────────────────

/// Shows the contents of a single shelf: its sub-shelves (Craft-style nesting)
/// then its leaves. Tapping a sub-shelf pushes another `ShelfView` onto
/// the same NavigationStack, giving arbitrary-depth navigation for free.
public struct ShelfView: View {
    public init(store: PinkhaStore, shelf: ShelfMetaFfi) {
        self.store = store
        self.shelf = shelf
    }
    @Bindable public var store: PinkhaStore
    public let shelf: ShelfMetaFfi
    /// Optional Composer — injected by `ContentView`. We read it to flip
    /// `currentContext` to this shelf on appear and back to `.root` on
    /// disappear, so the create bubble's "New …" land inside the shelf
    /// the user is looking at.
    @Environment(Composer.self) private var composer
    @Environment(TabManager.self) private var tabManager
    @Environment(BriefMessages.self) private var messages: BriefMessages?

    @State private var selection = RowSelection()
    @State private var showingBulkDeleteConfirm = false
    @Environment(AppSettings.self) private var settings
    @State private var showingNewSubShelf = false
    @State private var newSubShelfName = ""
    @State private var showingRename = false
    @State private var renameDraft = ""
    @State private var showingEmojiPicker = false
    @State private var recentEmojis: [String] = loadRecentEmojis()
    /// Leaf rename state owned at the ShelfView level so the
    /// long-press menu inside a leaf row can present a centered
    /// `.alert` — alerts attached inside a `.contextMenu` builder
    /// don't fire on iOS 26.
    @State private var shelfLeafRenaming: LeafMetaFfi?
    @State private var shelfLeafRenameDraft = ""
    /// Leaf id awaiting the "Add to a book" sheet — same reason as
    /// above, alerts/sheets inside `.contextMenu` lose their binding
    /// when the menu dismisses.
    @State private var shelfLeafAttachId: String?
    /// Cascade delete confirmation state. Sub-shelf swipe + toolbar
    /// Delete both stage their target here ; the single
    /// `.shelfDeleteDialog` attached to the `List` root below presents.
    @State private var pendingShelfDeletion: ShelfMetaFfi?
    /// Per-shelf sort key for the sub-shelves section. Each `ShelfView`
    /// gets its own persisted preference in `UserDefaults`, keyed by
    /// the shelf id — different shelves can have different sub-section
    /// sorts. `@State` plus manual `UserDefaults` read/write because
    /// `@AppStorage` only accepts literal string keys.
    @State private var subShelfSortKeyRaw: String = LibraryView.ShelfSortKey.manual.rawValue
    @State private var subShelfSortAsc: Bool = false
    private var subShelfSortDefaultsKey: String { "shelves.sortKey.\(shelf.id)" }
    private var subShelfSortAscDefaultsKey: String { "shelves.sortAsc.\(shelf.id)" }
    private var subShelfSortKey: LibraryView.ShelfSortKey {
        LibraryView.ShelfSortKey(rawValue: subShelfSortKeyRaw) ?? .manual
    }
    /// How this shelf's leaves are sorted and grouped: the Library's « All »
    /// menu, kept per shelf. A shelf nobody has sorted yet follows the
    /// Library's choice.
    @Environment(\.leaveWithLeaf) private var leaveWithLeaf
    @State private var leafSortKey: LibraryView.SortKey = .updatedAt
    @State private var leafSortAscending = false
    /// The order made by hand in this shelf (`Arrangement`).
    @State private var leafArrangement = ""
    @State private var leafGroupBy: LibraryView.GroupBy = .none
    private var leafSortDefaultsKey: String { "shelf.leaves.sortKey.\(shelf.id)" }
    private var leafSortAscDefaultsKey: String { "shelf.leaves.sortAsc.\(shelf.id)" }
    private var leafArrangementDefaultsKey: String { "shelf.leaves.arrangement.\(shelf.id)" }
    private var leafGroupByDefaultsKey: String { "shelf.leaves.groupBy.\(shelf.id)" }
    private func loadLeafSort() {
        let defaults = UserDefaults.standard
        let library = (key: defaults.string(forKey: "leaves.sortKey"),
                       ascending: defaults.bool(forKey: "leaves.sortAsc"),
                       groupBy: defaults.string(forKey: "leaves.groupBy"))
        leafSortKey = (defaults.string(forKey: leafSortDefaultsKey) ?? library.key)
            .flatMap(LibraryView.SortKey.init(rawValue:)) ?? .updatedAt
        leafArrangement = defaults.string(forKey: leafArrangementDefaultsKey) ?? ""
        leafSortAscending = defaults.object(forKey: leafSortAscDefaultsKey) == nil
            ? library.ascending
            : defaults.bool(forKey: leafSortAscDefaultsKey)
        leafGroupBy = (defaults.string(forKey: leafGroupByDefaultsKey) ?? library.groupBy)
            .flatMap(LibraryView.GroupBy.init(rawValue:)) ?? .none
    }
    private var leafSortBindings: (key: Binding<LibraryView.SortKey>,
                                   ascending: Binding<Bool>,
                                   groupBy: Binding<LibraryView.GroupBy>) {
        let defaults = UserDefaults.standard
        return (
            Binding(get: { leafSortKey }, set: {
                if $0 == .manual {
                    // As in the Library: from what is on screen, ungrouped.
                    let shown = inOrder(store.documentsInShelf(shelfId: shelf.id))
                    return arrangeLeavesByHand(
                        leafArrangement.isEmpty ? Arrangement.stored(shown.map(\.id)) : leafArrangement)
                }
                leafSortKey = $0
                defaults.set($0.rawValue, forKey: leafSortDefaultsKey)
            }),
            Binding(get: { leafSortAscending }, set: {
                leafSortAscending = $0
                defaults.set($0, forKey: leafSortAscDefaultsKey)
            }),
            Binding(get: { leafGroupBy }, set: {
                leafGroupBy = $0
                defaults.set($0.rawValue, forKey: leafGroupByDefaultsKey)
            })
        )
    }
    private func keepArrangement(_ arrangement: String) {
        leafArrangement = arrangement
        UserDefaults.standard.set(arrangement, forKey: leafArrangementDefaultsKey)
    }
    private func inOrder(_ docs: [LeafMetaFfi]) -> [WorkspaceItem] {
        LibraryOrdering.sorted(docs.map(WorkspaceItem.leaf), by: leafSortKey,
                               ascending: leafSortAscending, arrangement: leafArrangement, api: store.api,
                               recentlyViewed: tabManager.recentlyViewed)
    }
    private func leafMoveHandler(in group: LibraryView.ItemGroup.ID) -> ((IndexSet, Int) -> Void)? {
        // As in the Library: moving a row makes the sort Manual (#783).
        guard (leafSortKey == .manual && leafGroupBy == .none) || !selection.isActive else { return nil }
        // The list may call a closure it was given before the last sort: what
        // is on screen is read when the row drops (#787).
        return { source, destination in
            let groups = leafGroups(store.documentsInShelf(shelfId: shelf.id))
            guard let items = groups.first(where: { $0.id == group })?.items else { return }
            let isByHand = leafSortKey == .manual && leafGroupBy == .none
            let order = isByHand ? leafArrangement : Arrangement.stored(groups.flatMap(\.items).map(\.id))
            let moved = Arrangement.moving(items, from: source, to: destination, in: order, api: store.api)
            guard !isByHand else { return keepArrangement(moved) }
            withAnimation { arrangeLeavesByHand(moved) }
        }
    }
    private func arrangeLeavesByHand(_ arrangement: String) {
        keepArrangement(arrangement)
        leafGroupBy = .none
        leafSortKey = .manual
        UserDefaults.standard.set(leafGroupBy.rawValue, forKey: leafGroupByDefaultsKey)
        UserDefaults.standard.set(leafSortKey.rawValue, forKey: leafSortDefaultsKey)
    }
    private func leafGroups(_ docs: [LeafMetaFfi]) -> [LibraryView.ItemGroup] {
        LibraryOrdering.grouped(inOrder(docs), by: leafGroupBy, ascending: leafSortAscending,
                                       recentlyViewed: tabManager.recentlyViewed)
    }

    private func loadSubShelfSortKey() {
        if let saved = UserDefaults.standard.string(forKey: subShelfSortDefaultsKey) {
            subShelfSortKeyRaw = saved
        } else {
            subShelfSortKeyRaw = LibraryView.ShelfSortKey.manual.rawValue
        }
        subShelfSortAsc = UserDefaults.standard.bool(forKey: subShelfSortAscDefaultsKey)
    }
    private func pickSubShelfSort(_ key: LibraryView.ShelfSortKey) {
        subShelfSortKeyRaw = key.rawValue
        UserDefaults.standard.set(key.rawValue, forKey: subShelfSortDefaultsKey)
    }
    private func pickSubShelfSortOrder(_ asc: Bool) {
        subShelfSortAsc = asc
        UserDefaults.standard.set(asc, forKey: subShelfSortAscDefaultsKey)
    }
    private func subShelfMoveHandler() -> ((IndexSet, Int) -> Void)? {
        guard subShelfSortKey == .manual || !selection.isActive else { return nil }
        return { source, destination in
            var ids = sortedSubShelves.map(\.id)
            ids.move(fromOffsets: source, toOffset: destination)
            store.setShelvesManualOrder(orderedIds: ids)
            pickSubShelfSort(.manual)
        }
    }

    /// Most up-to-date copy of `shelf` so a rename / icon update reflects
    /// without popping back to the parent view. Re-derived from the store
    /// on each render — `store.listShelves()` is cheap (in-memory cache).
    private var current: ShelfMetaFfi {
        store.listShelves().first(where: { $0.id == shelf.id }) ?? shelf
    }

    private var outerShelf: ShelfMetaFfi? {
        current.parentId.flatMap { parentId in store.listShelves().first { $0.id == parentId } }
    }

    private var exitTitle: LocalizedStringKey {
        if let outerShelf { return "Take out to “\(outerShelf.name)”" }
        return "Take out to the Library"
    }

    private func file(_ leafId: String, in shelfId: String?) {
        withAnimation { store.move(leaf: leafId, toShelf: shelfId, telling: messages) }
    }

    private var sortedSubShelves: [ShelfMetaFfi] {
        sortShelves(store.childShelves(of: shelf.id), by: subShelfSortKey, ascending: subShelfSortAsc)
    }

    public var body: some View {
        let subShelves = sortedSubShelves
        let docs = store.documentsInShelf(shelfId: shelf.id)

        PinkhaList(selection: $selection.rows) {
            // ── Sub-shelves ───────────────────────────────────────────────
            Section {
                ForEach(subShelves, id: \.id) { sub in
                    NavigationLink(value: LibraryRoute.shelf(sub.id)) {
                        ShelfRow(store: store, shelf: sub) { target in
                            pendingShelfDeletion = target
                        }
                        .pinkhaListRowPress()
                    }
                    .swipeActions(edge: .trailing) {
                        Button(role: .destructive) {
                            pendingShelfDeletion = sub
                        } label: {
                            Label("Delete", systemImage: "trash")
                        }
                        .tint(.red)
                    }
                }
                .onMove(perform: subShelfMoveHandler())
                // Deleting a shelf asks what becomes of its contents: one at a
                // time, from its own menu. Only while selecting: outside it,
                // the modifier makes one tap push the shelf twice.
                .selectionDisabled(selection.isActive)

                Button {
                    newSubShelfName = ""
                    showingNewSubShelf = true
                } label: {
                    Label("New sub-shelf", systemImage: "books.vertical.fill")
                        .foregroundStyle(Color(uiColor: .label))
                }
            } header: {
                ShelvesSectionHeader(
                    title: "Shelves",
                    sortKey: subShelfSortKey,
                    sortAsc: subShelfSortAsc,
                    onPick: pickSubShelfSort,
                    onPickOrder: pickSubShelfSortOrder
                )
            }

            // ── Leaves ─────────────────────────────────────────────────
            if docs.isEmpty {
                Section {
                    Text("No leaves in this shelf yet.")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .center)
                        .padding(.vertical, 24)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                } header: {
                    SectionHeader(title: "Leaves")
                }
            } else if store.api != nil {
                ForEach(leafGroups(docs)) { group in
                    Section {
                        ForEach(group.items) { item in
                            if case .leaf(let doc) = item { leafRow(doc) }
                        }
                        .onMove(perform: leafMoveHandler(in: group.id))
                    } header: {
                        SectionHeader(title: group.title.map { LocalizedStringKey($0) } ?? "Leaves")
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .listTakesLeaves { file($0, in: shelf.id) }
        .macReadablePage(startsAtLeading: true)
        // The selection circles, readable: same as on the home. Out of
        // selection the shelf stays neutral.
        .tint(selection.isActive ? settings.accentColor : .primary)
        .environment(\.editMode, $selection.editMode)
        .macCreationToolbar()
        .floatingAction(isShown: !selection.isActive) { CreationMenu() }
        .leafExit(
            exitTitle,
            onDrop: { file($0, in: outerShelf?.id) }, onSpringLoad: leaveWithLeaf)
        .navigationTitle(displayTitle)
        .navigationBarTitleDisplayMode(.large)
        // « Done » takes the place of the way back, as on the home.
        .navigationBarBackButtonHidden(selection.isActive)
        .deleteSelectionDialog(isPresented: $showingBulkDeleteConfirm, count: selection.ids.count) {
            deleteSelected(among: docs)
        }
        .toolbar {
            if selection.isActive {
                ToolbarItem(placement: .topBarLeading) { SelectionModeButton(selection: $selection) }
                ToolbarItem(placement: .topBarTrailing) {
                    DeleteSelectionButton(selection: selection) { showingBulkDeleteConfirm = true }
                }
            } else {
                if !docs.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) { leafSortMenu }
                    ToolbarItem(placement: .topBarTrailing) {
                        SelectionModeButton(selection: $selection, showsIconOnly: true)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) { shelfMenu }
            }
        }
        .onAppear {
            composer.currentContext = .shelf(id: shelf.id)
            loadSubShelfSortKey()
            loadLeafSort()
        }
        // Another device's sort choices were written meanwhile.
        .onChange(of: store.mirroredPreferencesGeneration) {
            loadSubShelfSortKey()
            loadLeafSort()
        }
        .onDisappear {
            // Same guard as LeafView.onDisappear : SwiftUI may
            // fire the destination's onAppear before our onDisappear,
            // so we only reset when the context is still ours.
            if composer.currentContext == .shelf(id: shelf.id) {
                composer.currentContext = .root
            }
        }
        .alert("New sub-shelf", isPresented: $showingNewSubShelf) {
            TextField("Name", text: $newSubShelfName)
            Button("Create") {
                let trimmed = newSubShelfName.trimmingCharacters(in: .whitespaces)
                guard !trimmed.isEmpty else { return }
                store.createShelf(name: trimmed, parentId: shelf.id)
                store.load()
                newSubShelfName = ""
            }
            Button("Cancel", role: .cancel) { newSubShelfName = "" }
        }
        .alert("Rename shelf", isPresented: $showingRename) {
            TextField("Name", text: $renameDraft)
            Button("Rename") {
                let trimmed = renameDraft.trimmingCharacters(in: .whitespaces)
                guard !trimmed.isEmpty else { return }
                store.renameShelf(id: shelf.id, newName: trimmed)
            }
            Button("Cancel", role: .cancel) {}
        }
        .alert(
            "Rename leaf",
            isPresented: Binding(
                get: { shelfLeafRenaming != nil },
                set: { if !$0 { shelfLeafRenaming = nil } }
            )
        ) {
            TextField("Title", text: $shelfLeafRenameDraft)
            Button("Rename") {
                let trimmed = shelfLeafRenameDraft.trimmingCharacters(in: .whitespaces)
                if let doc = shelfLeafRenaming, !trimmed.isEmpty {
                    store.renameLeaf(id: doc.id, newTitle: trimmed)
                }
                shelfLeafRenaming = nil
            }
            Button("Cancel", role: .cancel) { shelfLeafRenaming = nil }
        }
        .sheet(
            item: Binding(
                get: { shelfLeafAttachId.map(BindLeafIdentifier.init) },
                set: { shelfLeafAttachId = $0?.id }
            )
        ) { wrapper in
            BindLeafToBookSheet(leafId: wrapper.id)
                .environment(messages)
                .environment(store)
                .presentationDetents([.large])
        }
        .shelfDeleteDialog(pending: $pendingShelfDeletion, store: store)
        .sheet(isPresented: $showingEmojiPicker) {
            EmojiPickerSheet(selection: current.icon, recents: recentEmojis) { emoji in
                store.updateShelfIcon(id: shelf.id, icon: emoji)
                recentEmojis = saveRecentEmoji(emoji)
                showingEmojiPicker = false
            }
        }
    }

    private func leafRow(_ doc: LeafMetaFfi) -> some View {
        NavigationLink(value: LibraryRoute.leaf(doc.id)) {
            LibraryRow(item: .leaf(doc),
                       displayDateIso: LibraryOrdering.displayDate(of: .leaf(doc), sortedBy: leafSortKey),
                       store: store)
                .pinkhaListRowPress()
        }
        .swipeActions(edge: .trailing) {
            Button(role: .destructive) {
                store.compost(leaf: doc.id, telling: messages)
            } label: {
                Label("Delete", systemImage: "trash")
            }
            .tint(.red)
        }
        .leafContextMenu(
            doc: doc,
            store: store,
            onRename: {
                shelfLeafRenameDraft = doc.titlePlain
                shelfLeafRenaming = doc
            },
            onAttachToBook: {
                shelfLeafAttachId = doc.id
            }
        )
    }

    /// The Library's sort menu, for this shelf's leaves.
    private var leafSortMenu: some View {
        let bindings = leafSortBindings
        return Menu {
            LibrarySortMenuSections(sortKey: bindings.key, ascending: bindings.ascending,
                                    groupBy: bindings.groupBy, accent: settings.accentColor)
        } label: {
            SortMenuIcon(isSorted: leafSortKey != .manual || leafGroupBy != .none)
        }
        .tint(.primary)
        .accessibilityLabel("Sort and group")
    }

    /// The selection goes first: a list refuses an update whose selection still
    /// names rows that just left.
    private func deleteSelected(among leaves: [LeafMetaFfi]) {
        let ids = leaves.map(\.id).filter(selection.ids.contains)
        withAnimation(.easeInOut(duration: 0.2)) { selection.leave() }
        store.deleteItems(leafIds: ids, bookIds: [])
    }

    /// Overflow menu: rename, set/clear icon. The icon picker re-uses the same
    /// EmojiPickerSheet as leaves so the experience stays consistent across
    /// the library.
    private var shelfMenu: some View {
        Menu {
            Button {
                renameDraft = current.name
                showingRename = true
            } label: {
                Label("Rename", systemImage: "pencil")
            }
            .tint(.primary)
            Button {
                showingEmojiPicker = true
            } label: {
                Label(current.icon == nil ? "Set icon" : "Change icon",
                      systemImage: "face.smiling")
            }
            .tint(.primary)
            if current.icon != nil {
                Button(role: .destructive) {
                    store.updateShelfIcon(id: shelf.id, icon: nil)
                } label: {
                    Label("Remove icon", systemImage: "xmark.circle")
                }
                .tint(.red)
            }
            Divider()
            Menu {
                Button {
                    withAnimation {
                        store.move(shelf: shelf.id, under: nil, telling: messages)
                        store.load()
                    }
                } label: {
                    Label("Library root", systemImage: "books.vertical.fill")
                }
                .tint(.primary)
                Divider()
                let candidates = store.listShelves().filter { $0.id != shelf.id }
                if candidates.isEmpty {
                    Text("No other shelves yet")
                } else {
                    ForEach(candidates, id: \.id) { other in
                        Button {
                            withAnimation {
                                store.move(shelf: shelf.id, under: other.id, telling: messages)
                                store.load()
                            }
                        } label: {
                            Label(other.name, systemImage: "books.vertical.fill")
                        }
                        .tint(.primary)
                    }
                }
            } label: {
                Label("Move to…", systemImage: "arrow.uturn.right.circle")
            }
            .tint(.primary)
            Divider()
            Button(role: .destructive) {
                pendingShelfDeletion = current
            } label: {
                Label("Delete", systemImage: "trash")
            }
            .tint(.red)
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel("More actions")
    }

    /// Prepends the emoji to the navigation title when set, so the user
    /// sees their chosen icon at the top of the shelf view too. A symbol
    /// icon is left out: the title is a plain string, and an `sf:` name
    /// spelled out there would read as garbage.
    private var displayTitle: String {
        if case .emoji(let emoji) = IconKind.parse(current.icon) {
            return "\(emoji)  \(current.name)"
        }
        return current.name
    }
}

// ── Shelf row ────────────────────────────────────────────────────────────────

/// Row used by both `ShelfView` (sub-shelves) and `ShelvesSectionView`
/// (root-level shelves) — shows the emoji icon when set, falling back to
/// the system shelf symbol otherwise. Hosts the long-press context menu
/// (rename / icon / delete). A leaf dropped on it is filed in the shelf.
public struct ShelfRow: View {
    public init(store: PinkhaStore,
                shelf: ShelfMetaFfi,
                onDeleteRequest: ((ShelfMetaFfi) -> Void)? = nil) {
        self.store = store
        self.shelf = shelf
        self.onDeleteRequest = onDeleteRequest
    }
    @Bindable public var store: PinkhaStore
    public let shelf: ShelfMetaFfi
    /// Bubbled up to the row's host (LibraryView / ShelfView) which
    /// owns the cascade-delete confirmation dialog at the List root
    /// — Section / row level can't present a `confirmationDialog`.
    /// `nil` falls back to a direct `store.deleteShelf(id:)` (legacy
    /// callers like SearchView that don't need the dialog).
    public var onDeleteRequest: ((ShelfMetaFfi) -> Void)?

    @Environment(\.shelfSpringLoader) private var springLoader
    @Environment(BriefMessages.self) private var messages: BriefMessages?
    @State private var showingRename = false
    @State private var renameDraft = ""
    @State private var showingEmojiPicker = false
    @State private var recentEmojis: [String] = loadRecentEmojis()

    private var openUnderLeaf: (@MainActor () -> Void)? {
        guard let springLoader else { return nil }
        return { springLoader(shelf.id) }
    }

    public var body: some View {
        HStack(spacing: 12) {
            if let icon = shelf.icon, !icon.isEmpty {
                IconView(icon: icon, textStyle: .title3).frame(width: 28)
            } else {
                Image(systemName: "books.vertical").foregroundStyle(Color(uiColor: .label)).frame(width: 28)
            }
            Text(shelf.name)
        }
        .padding(.vertical, 4)
        .padding(.horizontal, 6)
        .contextMenu {
            // Per-button `.tint(.primary)` for the neutral entries +
            // `.tint(.red)` on Delete — same norm as
            // `LeafContextMenuContent`. Without it iOS paints the icons
            // in the surrounding accent color.
            Button {
                renameDraft = shelf.name
                showingRename = true
            } label: {
                Label("Rename", systemImage: "pencil")
            }
            .tint(.primary)
            Button {
                showingEmojiPicker = true
            } label: {
                Label(shelf.icon == nil ? "Set icon" : "Change icon",
                      systemImage: "face.smiling")
            }
            .tint(.primary)
            if shelf.icon != nil {
                Button(role: .destructive) {
                    store.updateShelfIcon(id: shelf.id, icon: nil)
                } label: {
                    Label("Remove icon", systemImage: "xmark.circle")
                }
                .tint(.red)
            }
            Divider()
            Menu {
                Button {
                    withAnimation {
                        store.move(shelf: shelf.id, under: nil, telling: messages)
                        store.load()
                    }
                } label: {
                    Label("Library root", systemImage: "books.vertical.fill")
                }
                .tint(.primary)
                Divider()
                let candidates = store.listShelves().filter { $0.id != shelf.id }
                if candidates.isEmpty {
                    Text("No other shelves yet")
                } else {
                    ForEach(candidates, id: \.id) { other in
                        Button {
                            withAnimation {
                                store.move(shelf: shelf.id, under: other.id, telling: messages)
                                store.load()
                            }
                        } label: {
                            Label(other.name, systemImage: "books.vertical.fill")
                        }
                        .tint(.primary)
                    }
                }
            } label: {
                Label("Move to…", systemImage: "arrow.uturn.right.circle")
            }
            .tint(.primary)
            Divider()
            Button(role: .destructive) {
                if let onDeleteRequest {
                    onDeleteRequest(shelf)
                } else {
                    store.deleteShelf(id: shelf.id)
                }
            } label: {
                Label("Delete", systemImage: "trash")
            }
            .tint(.red)
        }
        .listRowDrag(ListRowDrag(
            icon: shelf.icon, symbolWithoutIcon: "books.vertical", title: shelf.name,
            onDropLeaf: { leafId in
                withAnimation { store.move(leaf: leafId, toShelf: shelf.id, telling: messages) }
            },
            onSpringLoad: openUnderLeaf))
        .alert("Rename shelf", isPresented: $showingRename) {
            TextField("Name", text: $renameDraft)
            Button("Rename") {
                let trimmed = renameDraft.trimmingCharacters(in: .whitespaces)
                guard !trimmed.isEmpty else { return }
                store.renameShelf(id: shelf.id, newName: trimmed)
            }
            Button("Cancel", role: .cancel) {}
        }
        .sheet(isPresented: $showingEmojiPicker) {
            EmojiPickerSheet(selection: shelf.icon, recents: recentEmojis) { emoji in
                store.updateShelfIcon(id: shelf.id, icon: emoji)
                recentEmojis = saveRecentEmoji(emoji)
                showingEmojiPicker = false
            }
        }
    }
}

// ── Shelves section ───────────────────────────────────────────────────────────

/// Section that lists top-level shelves in `LibraryView`. Mirrors the
/// PINNED section : trailing sort menu in the header (Manual / Name /
/// Created / Updated); a shelf moved by hand makes it Manual.
public struct ShelvesSectionView: View {
    @Bindable public var store: PinkhaStore
    /// Sort key for the Library home's root SHELVES section. Distinct
    /// from each sub-shelf's preference (which is stored under
    /// `shelves.sortKey.<uuid>`) so the user can sort every section
    /// independently.
    @AppStorage("shelves.sortKey.root") private var sortKeyRaw: String = LibraryView.ShelfSortKey.manual.rawValue
    @AppStorage("shelves.sortAsc.root") private var sortAsc: Bool = false
    @Environment(AppSettings.self) private var settings
    @State private var showingNewShelf = false
    @State private var newShelfName = ""
    /// Bubbled UP to `LibraryView` because `confirmationDialog` can't
    /// present from inside a `Section` — Section isn't a presentation
    /// container, so attaching the dialog here makes it silently
    /// no-op. The caller (LibraryView) owns the state + dialog at the
    /// List / NavigationStack level where presentation actually works.
    public var onDeleteRequest: (ShelfMetaFfi) -> Void
    private let isSelecting: Bool

    public init(store: PinkhaStore, isSelecting: Bool,
                onDeleteRequest: @escaping (ShelfMetaFfi) -> Void) {
        self.store = store
        self.isSelecting = isSelecting
        self.onDeleteRequest = onDeleteRequest
    }

    private var sortKey: LibraryView.ShelfSortKey {
        LibraryView.ShelfSortKey(rawValue: sortKeyRaw) ?? .manual
    }

    public var body: some View {
        Section {
            ForEach(sortedShelves, id: \.id) { shelf in
                // Value-based push so the shelf lands in the parent
                // `LibraryView`'s `path` — mandatory for the
                // swipe-back fix.
                RouteLink(route: .shelf(shelf.id)) {
                    ShelfRow(store: store, shelf: shelf) { target in
                        onDeleteRequest(target)
                    }
                }
                .swipeActions(edge: .trailing) {
                    Button(role: .destructive) {
                        onDeleteRequest(shelf)
                    } label: {
                        Label("Delete", systemImage: "trash")
                    }
                    .tint(.red)
                }
            }
            .onMove(perform: moveHandler)
            // Same rule as in a shelf. They could be ticked here, and the
            // deletion skipped them without a word.
            .selectionDisabled(isSelecting)

            Button {
                showingNewShelf = true
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "books.vertical.fill")
                        .font(.pinkha(.title3))
                        .foregroundStyle(Color(uiColor: .label))
                        .frame(width: 28)
                    Text("New Shelf").foregroundStyle(Color(uiColor: .label))
                }
            }
            .pinkhaHoverRow()
        } header: {
            ShelvesSectionHeader(
                title: "Shelves",
                sortKey: sortKey,
                sortAsc: sortAsc,
                onPick: { key in sortKeyRaw = key.rawValue },
                onPickOrder: { asc in sortAsc = asc }
            )
        }
        .alert("New Shelf", isPresented: $showingNewShelf) {
            TextField("Name", text: $newShelfName)
            Button("Create") {
                guard !newShelfName.trimmingCharacters(in: .whitespaces).isEmpty else { return }
                store.createShelf(name: newShelfName)
                newShelfName = ""
            }
            Button("Cancel", role: .cancel) { newShelfName = "" }
        }
    }

    private var sortedShelves: [ShelfMetaFfi] {
        sortShelves(store.childShelves(of: nil), by: sortKey, ascending: sortAsc)
    }

    private var moveHandler: ((IndexSet, Int) -> Void)? {
        guard sortKey == .manual || !isSelecting else { return nil }
        return { source, destination in
            var ids = sortedShelves.map(\.id)
            ids.move(fromOffsets: source, toOffset: destination)
            store.setShelvesManualOrder(orderedIds: ids)
            sortKeyRaw = LibraryView.ShelfSortKey.manual.rawValue
        }
    }
}

/// Reusable sort header for the SHELVES (root + sub-shelves) sections.
/// Same shape as `LibraryView.pinnedSectionHeader` so the visual /
/// behavioural language is consistent.
struct ShelvesSectionHeader: View {
    let title: LocalizedStringKey
    let sortKey: LibraryView.ShelfSortKey
    let sortAsc: Bool
    let onPick: (LibraryView.ShelfSortKey) -> Void
    let onPickOrder: (Bool) -> Void

    var body: some View {
        HStack {
            SectionHeader(title: title)
            Spacer()
            Menu {
                Section("Sort by") {
                    ForEach(LibraryView.ShelfSortKey.allCases) { key in
                        MenuChoice(isSelected: sortKey == key) { onPick(key) } label: {
                            ShelfSortRow(label: key.label,
                                         systemImage: key.systemImage,
                                         isSelected: sortKey == key)
                        }
                        .tint(.primary)
                    }
                }
                // Order picker hidden when Manual is active : the
                // hand-dragged arrangement IS the order.
                if sortKey != .manual {
                    Section("Order") {
                        MenuChoice(isSelected: sortAsc) { onPickOrder(true) } label: {
                            ShelfSortRow(label: "Ascending",
                                         systemImage: "arrow.up",
                                         isSelected: sortAsc)
                        }
                        .tint(.primary)
                        MenuChoice(isSelected: !sortAsc) { onPickOrder(false) } label: {
                            ShelfSortRow(label: "Descending",
                                         systemImage: "arrow.down",
                                         isSelected: !sortAsc)
                        }
                        .tint(.primary)
                    }
                }
            } label: {
                SortMenuIcon(isSorted: sortKey != .manual, in: .sectionHeader)
                    .font(.pinkha(.body))
                    .foregroundStyle(.secondary)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .pinkhaHoverControl(cornerRadius: 14, outset: 5)
        }
    }
}

/// One row inside the SHELVES sort menu — same iOS workaround as
/// `LibraryView.pickerOption` : pre-bake the checkmark colour into a
/// UIImage so the tint survives the surrounding Menu.
private struct ShelfSortRow: View {
    let label: LocalizedStringKey
    let systemImage: String
    let isSelected: Bool
    @Environment(AppSettings.self) private var settings

    var body: some View {
        Label {
            Text(label)
        } icon: {
            if isSelected && !Platform.isMac {
                Image(uiImage: tintedSymbol("checkmark",
                                            color: UIColor(settings.accentColor)))
            } else {
                Image(systemName: systemImage)
            }
        }
    }
}

/// Sorts the input array by `key`. Manual orders by `manual_order`
/// (NULL after non-NULL), other keys fall back to the natural sort.
/// When `ascending` is true, the result is reversed (Manual ignores
/// the flag — the user's hand arrangement is the order). Shared
/// between root + sub-shelves sections so the comparator stays in
/// one place.
func sortShelves(_ shelves: [ShelfMetaFfi],
                 by key: LibraryView.ShelfSortKey,
                 ascending: Bool = false) -> [ShelfMetaFfi] {
    let base: [ShelfMetaFfi]
    switch key {
    case .manual:
        return shelves.sorted { a, b in
            switch (a.manualOrder, b.manualOrder) {
            case (let lhs?, let rhs?): return lhs < rhs
            case (_?, nil):            return true
            case (nil, _?):            return false
            case (nil, nil):           return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
            }
        }
    case .name:
        base = shelves.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    case .createdAt:
        base = shelves.sorted { $0.createdAt > $1.createdAt }
    case .updatedAt:
        base = shelves.sorted { $0.updatedAt > $1.updatedAt }
    }
    return ascending ? base.reversed() : base
}
