import SwiftUI
import PinkhaComposer
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

// ── Tab 2: Books ──────────────────────────────────────────────────────────

/// Home screen for the Books tab — lists all books. Creation is
/// global, hosted by `ContentView`'s create bubble accessory; this view
/// keeps only the list, the empty state and the destructive overflow.
public struct BooksHomeView: View {
    /// Book awaiting the delete confirmation dialog — swiping Delete
    /// stages the row here instead of deleting straight away so the user
    /// chooses whether the pages inside go with it.
    @State private var pendingDeletion: BookMetaFfi?

    @Bindable public var store: PinkhaStore
    @Environment(AppSettings.self) private var settings
    @Environment(Composer.self) private var composer

    /// The Books tab's sort, remembered apart from the Library's.
    @AppStorage("books.sortKey") private var sortKeyRaw: String = BooksSortKey.default.rawValue
    @AppStorage("books.sortAsc") private var sortAscending: Bool = false

    private var sortKey: BooksSortKey {
        BooksSortKey(rawValue: sortKeyRaw) ?? .default
    }

    /// Book to open once the list is on screen — App Store screenshots
    /// only (`--store-screenshots --screen book`, PRO-164). The rows push
    /// through `NavigationLink(destination:)`, which nothing outside can
    /// trigger; this goes through `navigationDestination(item:)` instead.
    private let openOnAppear: String?
    @State private var openedBookId: String?

    public init(store: PinkhaStore, openOnAppear: String? = nil) {
        self.store = store
        self.openOnAppear = openOnAppear
    }
    /// Apple-Music-style zoom transition source ; the destination
    /// `BookView` pairs it with `.navigationTransition(.zoom(...))`
    /// so opening a row reads as the card expanding into the editor.
    /// Same surface as `LibraryView.docZoom`.
    @Namespace private var dbZoom
    /// The sort button keeps its place from the Library: it rebounds.
    @State private var arrivals = 0

    public var body: some View { 
        NavigationStack {
            List {
                    if store.books.isEmpty {
                        Section {
                            BooksEmptyState()
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 48)
                                .listRowBackground(Color.clear)
                                .listRowSeparator(.hidden)
                        }
                    } else {
                        Section {
                            if let api = store.api {
                                ForEach(sortedBooks, id: \.id) { db in
                                    NavigationLink(destination:
                                        BookView(bookId: db.id, api: api,
                                                     onDisappear: store.load)
                                            .navigationTransition(.zoom(sourceID: db.id, in: dbZoom))
                                    ) {
                                        BookRow(db: db, dateIso: sortKey.displayDate(of: db))
                                    }
                                    .matchedTransitionSource(id: db.id, in: dbZoom)
                                    .swipeActions(edge: .trailing) {
                                        Button(role: .destructive) {
                                            pendingDeletion = db
                                        } label: {
                                            Label("Delete", systemImage: "trash")
                                        }
                                        .tint(.red)
                                    }
                                }
                                // Drag to reorder exists only in Manual: under
                                // any other key the next load would put the
                                // row straight back.
                                .onMove(perform: moveHandler)
                            } else {
                                ProgressView()
                            }
                        } header: {
                            SectionHeader(title: "All books")
                        }
                    }
                }
            .listStyle(.insetGrouped)
            .macReadablePage(startsAtLeading: true)
            .macCreationToolbar()
            .navigationTitle("Books")
            .navigationBarTitleDisplayMode(.large)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    if !store.books.isEmpty { sortMenuButton }
                }
                if UIDevice.current.userInterfaceIdiom == .mac {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("New Book", systemImage: "plus", action: composer.openNewBook)
                            .tint(.primary)
                    }
                }
            }
            .onAppear { arrivals += 1 }
            .floatingAction {
                Button(action: composer.openNewBook) { FloatingActionLabel("New Book", systemImage: "plus") }
            }
            .databaseDeleteDialog(pending: $pendingDeletion, store: store)
            .navigationDestination(item: $openedBookId) { id in
                if let api = store.api {
                    BookView(bookId: id, api: api, onDisappear: store.load)
                }
            }
            .task {
                // `.task`, not `onAppear` : a push from `onAppear` reopens
                // the update recursion documented in CLAUDE.md.
                guard let id = openOnAppear, openedBookId == nil else { return }
                try? await Task.sleep(for: .milliseconds(600))
                openedBookId = id
            }
        }
    }
}

// ── Sort ──────────────────────────────────────────────────────────────────────

extension BooksHomeView {
    /// The books in the chosen order, sorted by Rust.
    private var sortedBooks: [BookMetaFfi] {
        store.sortedBooks(by: sortKey.ffi, ascending: sortAscending)
    }

    private var moveHandler: ((IndexSet, Int) -> Void)? {
        guard sortKey.allowsReordering else { return nil }
        return { source, destination in
            var ids = sortedBooks.map(\.id)
            ids.move(fromOffsets: source, toOffset: destination)
            store.setBooksManualOrder(orderedIds: ids)
        }
    }

    /// The Library's sort menu, same place, same rows: the shared
    /// `SortMenuSections`, without Group by (a book list has no groups).
    private var sortMenuButton: some View {
        Menu {
            SortMenuSections(
                key: Binding(get: { sortKey }, set: { sortKeyRaw = $0.rawValue }),
                ascending: $sortAscending,
                showsOrder: sortKey.hasDirection,
                accent: settings.accentColor)
        } label: {
            Image(systemName: "line.3.horizontal.decrease.circle")
                .symbolEffect(.bounce, value: arrivals)
        }
        // Neutral chrome, as the Library's: not the tab's accent.
        .tint(.primary)
        .accessibilityLabel("Sort")
        .accessibilityIdentifier("booksSortMenu")
    }
}

// ── Row ───────────────────────────────────────────────────────────────────────

private struct BookRow: View {
    let db: BookMetaFfi
    /// The date the list is sorted by (`BooksSortKey.displayDate`).
    let dateIso: String

    public var body: some View {
        HStack(spacing: 12) {
            iconView
            VStack(alignment: .leading, spacing: 4) {
                Group {
                    if db.titlePlain.isEmpty { Text("Untitled") } else { Text(db.titlePlain) }
                }
                    .font(.pinkha(.body).weight(.medium))
                if let date = formattedDate(dateIso) {
                    Text(date).font(.pinkha(.caption)).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.vertical, 2)
    }

    /// Renders the book's icon — the emoji glyph when one was
    /// imported / picked, else the built-in tablecells placeholder.
    @ViewBuilder
    private var iconView: some View {
        if let icon = db.icon, !icon.isEmpty {
            IconView(icon: icon, textStyle: .title2)
                .frame(width: MacTextSize.metric(34), height: MacTextSize.metric(34))
        } else {
            Image(systemName: "book")
                .font(.pinkha(.body).weight(.medium))
                .foregroundStyle(.secondary)
                .frame(width: MacTextSize.metric(34), height: MacTextSize.metric(34))
                .background(.secondary.opacity(0.12),
                             in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
    }

    private func formattedDate(_ iso: String) -> String? {
        guard let date = parsePinkhaDate(iso) else { return nil }
        return date.formatted(.relative(presentation: .named, unitsStyle: .wide))
    }
}

// ── Empty state ───────────────────────────────────────────────────────────────

private struct BooksEmptyState: View {
    public var body: some View {
        ContentUnavailableView(
            "No books",
            systemImage: "book",
            description: Text("Tap + to make your first book.")
        )
    }
}
