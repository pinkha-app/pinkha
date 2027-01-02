import LeafFeature
import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

// ── Sort + group derivation for the "All" list ────────────────────────────
//
// Extracted into its own file so the body of `LibraryView` doesn't
// trip the SwiftUI type checker — adding the toolbar Menu with three
// nested Pickers + the grouping branches inline pushed `body` past the
// "unable to type-check in reasonable time" wall on first attempt.

public extension LibraryView {

    /// One contiguous Section of items the List can render. Title is the
    /// header (e.g. "Today", "B"); `id` is stable so SwiftUI diffs cells
    /// correctly across re-sorts.
    struct ItemGroup: Identifiable {
        public let id: String
        let title: String?  // nil = no header (used for the .none grouping)
        let items: [WorkspaceItem]
    }

    // ── Sorting ───────────────────────────────────────────────────────────

    /// Returns `store.items` sorted by the active `sortKey`/`sortAscending`,
    /// filtered by the optional "hide books" toggle.
    var sortedItems: [WorkspaceItem] {
        let base: [WorkspaceItem]
        if hideBooks {
            base = store.items.filter {
                if case .book = $0 { return false }
                return true
            }
        } else {
            base = store.items
        }
        return inOrder(base)
    }

    private func inOrder(_ items: [WorkspaceItem]) -> [WorkspaceItem] {
        LibraryOrdering.sorted(items, by: sortKey, ascending: sortAscending,
                               arrangement: arrangement, api: store.api,
                               recentlyViewed: tabManager.recentlyViewed)
    }

    /// The first time, the order made by hand starts from what is on screen.
    /// Rows are only dragged in one flat list: the grouping goes.
    private func pick(_ key: SortKey) {
        if key == .manual {
            if arrangement.isEmpty { arrangement = Arrangement.stored(inOrder(store.items).map(\.id)) }
            groupByRaw = GroupBy.none.rawValue
        }
        sortKeyRaw = key.rawValue
    }

    /// A row moved by hand makes the order the reader's own: what is on screen
    /// becomes the arrangement, and the sort becomes Manual (#783).
    private func moveHandler(in group: ItemGroup.ID) -> ((IndexSet, Int) -> Void)? {
        guard (sortKey == .manual && groupBy == .none) || !selection.isActive else { return nil }
        // The list may call a closure it was given before the last sort: what
        // is on screen is read when the row drops (#787).
        return { source, destination in
            guard let items = groupedItems.first(where: { $0.id == group })?.items else { return }
            let isByHand = sortKey == .manual && groupBy == .none
            let order = isByHand ? arrangement : Arrangement.stored(shownOrder)
            arrangement = Arrangement.moving(items, from: source, to: destination, in: order, api: store.api)
            guard !isByHand else { return }
            withAnimation {
                groupByRaw = GroupBy.none.rawValue
                sortKeyRaw = SortKey.manual.rawValue
            }
        }
    }

    /// The list as it reads now, group after group, hidden books included.
    private var shownOrder: [String] {
        LibraryOrdering.grouped(inOrder(store.items), by: groupBy, ascending: sortAscending,
                                recentlyViewed: tabManager.recentlyViewed)
            .flatMap(\.items).map(\.id)
    }

    // ── Grouping ──────────────────────────────────────────────────────────

    /// `sortedItems` partitioned into `ItemGroup`s according to
    /// `groupBy`. With `.none` returns a single header-less group so
    /// the List rendering path is uniform.
    var groupedItems: [ItemGroup] {
        LibraryOrdering.grouped(sortedItems, by: groupBy, ascending: sortAscending,
                                recentlyViewed: tabManager.recentlyViewed)
    }

    /// ISO date string to show under each row's title — follows the
    /// active sort key so what the user sees matches what they sorted
    /// by. `lastOpened` and `name` have no natural per-row timestamp,
    /// so they fall back to `updatedAt` (= "last touched").
    func displayDate(for item: WorkspaceItem) -> String {
        LibraryOrdering.displayDate(of: item, sortedBy: sortKey)
    }

    // ── Row + Section rendering ───────────────────────────────────────────

    /// One Section of the grouped "All" list — extracted so the body of
    /// `LibraryView` doesn't push the SwiftUI type checker past the
    /// "unable to type-check in reasonable time" wall.
    @ViewBuilder
    func groupSection(_ group: ItemGroup, api: PinkhaApi) -> some View {
        Section {
            ForEach(group.items) { item in
                itemRow(item, api: api)
                    // Explicit swipeActions (not `.onDelete`) so the
                    // trash icon + label match every other swipe delete
                    // in the app.
                    .swipeActions(edge: .trailing) {
                        Button(role: .destructive) {
                            switch item {
                            case .leaf(let d):      store.compost(leaf: d.id, telling: messages)
                            // Stage the dialog — the user picks whether
                            // the pages inside follow the book.
                            case .book(let db): pendingBookDeletion = db
                            }
                        } label: {
                            Label("Delete", systemImage: "trash")
                        }
                        .tint(.red)
                    }
            }
            .onMove(perform: moveHandler(in: group.id))
        } header: {
            // No grouping → single "All" header. Grouped → the bucket
            // title (Today / "B" / This week / etc.).
            SectionHeader(title: group.title.map { LocalizedStringKey($0) } ?? "All")
        }
    }

    /// One menu row in the Mail.app style — `SortMenuOption`, shared with
    /// the Books tab, in the app's accent colour.
    func pickerOption(label: LocalizedStringKey,
                      systemImage: String,
                      isSelected: Bool) -> some View {
        SortMenuOption(label: label, systemImage: systemImage,
                       isSelected: isSelected, accent: settings.accentColor)
    }

    /// Returns a `UIImage` rendition of `name` painted in `color`.
    func tintedSymbol(_ name: String, color: UIColor) -> UIImage {
        Self.tintedSymbolStatic(name, color: color)
    }
    /// File-scope copy of `tintedSymbol` exposed so non-`LibraryView`
    /// callers (`ShelvesSectionView`, `ShelfSortRow`) can pre-bake
    /// their own checkmark icons with the same recipe.
    static func tintedSymbolStatic(_ name: String, color: UIColor) -> UIImage {
        SortMenuOption.tintedSymbol(name, color: color)
    }
}

/// Top-level shim so callers outside `LibraryView` can use the same
/// pre-tinted SF Symbol recipe without instantiating a view. Annotated
/// `@MainActor` because every caller (`ShelvesSectionView`,
/// `ShelfSortRow`) already runs on the main actor — making it explicit
/// kills the Swift 6 "MainActor-isolated method called from nonisolated
/// context" warning.
@MainActor
func tintedSymbol(_ name: String, color: UIColor) -> UIImage {
    LibraryView.tintedSymbolStatic(name, color: color)
}

extension LibraryView {

    // ── Toolbar Menu ──────────────────────────────────────────────────────

    /// Trailing-toolbar menu : Sort by / Order / Group by. Each section
    /// uses explicit `Button`s instead of `Picker(.inline)` because in
    /// iOS 26, an inline Picker inside a `Menu` swallows the parent
    /// `Section`'s title — the user sees rows + dividers but no
    /// section headers. Manual checkmark = `Label(checked)` swap on
    /// the active item.
    @ViewBuilder
    var sortMenuButton: some View {
        Menu {
            LibrarySortMenuSections(
                sortKey: Binding(get: { sortKey }, set: pick),
                ascending: $sortAscending,
                groupBy: Binding(get: { groupBy }, set: { groupByRaw = $0.rawValue }),
                accent: settings.accentColor)
            Section("Show") {
                // `Toggle` inside a Menu renders as a tappable row with a
                // checkmark — same vocabulary as the SortKey / GroupBy
                // pickers above. The books tab is unaffected.
                Toggle(isOn: Binding(
                    get: { !hideBooks },
                    set: { hideBooks = !$0 }
                )) {
                    Label("Books", systemImage: "book.fill")
                }
                Toggle(isOn: Binding(
                    get: { !hidePinnedSection },
                    set: { hidePinnedSection = !$0 }
                )) {
                    Label("Pinned", systemImage: "pin.fill")
                }
            }
        } label: {
            SortMenuIcon(isSorted: sortKey != .manual || groupBy != .none)
        }
        // Neutral chrome — the sort icon shouldn't pick up the
        // TabView's accent color (per the .tint(.primary) convention
        // we follow for non-accent UI chrome).
        .tint(.primary)
        .accessibilityLabel("Sort and group")
    }
}

