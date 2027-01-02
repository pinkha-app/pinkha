import SwiftUI
import PinkhaComposer
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import LeafFeature
import BookFeature
import LibraryFeature

// ── Search tab ────────────────────────────────────────────────────────────────

/// Search tab — full-library super search. Hits four axes in parallel
/// (leaf titles, leaf content, book titles, shelf names) and groups
/// the matches in sections. Each section is hidden when empty.
public struct SearchView: View {
    public init(store: PinkhaStore) { self.store = store }
    @Bindable public var store: PinkhaStore
    @Environment(AppSettings.self) private var settings
    @Environment(Composer.self) private var composer
    @State private var query = ""
    /// What `searchedQuery` found. Computed once per settled query: `body`
    /// reads it nine times per pass.
    @State private var results: PinkhaStore.SuperSearchResults = .empty
    /// The query `results` answer, which lags behind the one being typed.
    @State private var searchedQuery = ""
    @State private var isSearching = false
    /// Long-press menu state — same menu as the Library (`leafContextMenu`).
    @State private var renamingLeaf: LeafMetaFfi?
    @State private var allTags: [TagFfi] = []
    @State private var renameDraft = ""
    @State private var bindingLeafId: String?

    public var body: some View {
        NavigationStack {
            PinkhaList {
                if query.isEmpty {
                    Label("Type to search", systemImage: "text.magnifyingglass")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .center)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .padding(.top, 32)
                    tagSection(allTags)
                } else if results.isEmpty, searchedQuery != query {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .padding(.top, 32)
                } else if results.isEmpty {
                    // System no-results layout — matches Photos / Mail's
                    // "No Results for X" page, including the localized
                    // title, magnifying-glass art and quoted query.
                    ContentUnavailableView.search(text: query)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .padding(.top, 16)
                } else if let api = store.api {
                    tagSection(results.tags.filter { "#\($0.name)" != query })
                    if !results.leavesByTitle.isEmpty {
                        Section {
                            ForEach(results.leavesByTitle, id: \.id) { doc in
                                NavigationLink(
                                    destination: OpenedLeaf(leafId: doc.id, api: api,
                                                            onDisappear: store.load)
                                ) { LibraryRow(item: .leaf(doc), store: store).pinkhaListRowPress() }
                                .leafContextMenu(doc: doc, store: store,
                                                 onRename: { startRename(doc) },
                                                 onAttachToBook: { bindingLeafId = doc.id })
                            }
                        } header: { SectionHeader(title: "Leaves") }
                    }
                    if !results.leavesByContent.isEmpty {
                        ForEach(groupHits(results.leavesByContent),
                                id: \.doc.id) { group in
                            Section {
                                ForEach(group.hits, id: \.blockId) { hit in
                                    NavigationLink(
                                        destination: OpenedLeaf(
                                            leafId: hit.doc.id,
                                            api: api,
                                            onDisappear: store.load,
                                            scrollToBlockId: hit.blockId
                                        )
                                    ) {
                                        SnippetRow(hit: hit, query: query).pinkhaListRowPress()
                                    }
                                    // A snippet stands for its leaf: the same
                                    // menu, acting on the whole leaf.
                                    .leafContextMenu(doc: hit.doc, store: store,
                                                     onRename: { startRename(hit.doc) },
                                                     onAttachToBook: { bindingLeafId = hit.doc.id })
                                }
                            } header: {
                                LeafHitSectionHeader(doc: group.doc)
                            }
                        }
                    }
                    if !results.books.isEmpty {
                        Section {
                            ForEach(results.books, id: \.id) { db in
                                NavigationLink(
                                    destination: BookView(bookId: db.id, api: api,
                                                              onDisappear: store.load)
                                ) { LibraryRow(item: .book(db)).pinkhaListRowPress() }
                            }
                        } header: { SectionHeader(title: "Books") }
                    }
                    if !results.shelves.isEmpty {
                        Section {
                            ForEach(results.shelves, id: \.id) { shelf in
                                NavigationLink(
                                    destination: ShelfView(store: store, shelf: shelf)
                                ) { ShelfRow(store: store, shelf: shelf).pinkhaListRowPress() }
                            }
                        } header: { SectionHeader(title: "Shelves") }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .macReadablePage(startsAtLeading: true)
            .scrollDismissesKeyboard(.interactively)
            .macCreationToolbar()
            .macShowSidebarButton()
            .navigationTitle("Search")
            .searchable(text: $query, isPresented: $isSearching, prompt: "Search leaves, content, books, shelves…")
            // iOS 26 : collapse the search field into the trailing nav icon
            // when the user starts scrolling, matching Photos / Mail. The
            // icon expands back when tapped or scrolled to the top.
            .searchToolbarBehavior(.minimize)
            .autocorrectionDisabled()
            // `.task(id:)` cancels the previous run whenever `query` changes:
            // only what the reader settles on for 150 ms is looked for. What
            // was found before stays until the answer comes.
            //
            // Keyed on the library's load generation too: a rename, pin or
            // compost made from the long-press menu reloads the store, and
            // the cached results must follow instead of showing the old state.
            .task(id: SearchRefreshKey(query: query, generation: store.loadGeneration)) {
                let pending = query
                guard !pending.isEmpty else {
                    results = .empty
                    searchedQuery = ""
                    allTags = await store.tagsInBackground()
                    return
                }
                try? await Task.sleep(for: .milliseconds(150))
                guard !Task.isCancelled else { return }
                let found = await store.superSearchInBackground(query: pending)
                guard !Task.isCancelled else { return }
                results = found
                searchedQuery = pending
            }
            // `.searchable` is backed by `UISearchTextField` which
            // ignores SwiftUI's `.tint` env. We push the colour
            // through the UIKit appearance proxy — applies to search
            // bars instantiated after this point, which covers the
            // re-mount that happens when the toggle flips.
            .alert("Rename", isPresented: Binding(
                get: { renamingLeaf != nil },
                set: { if !$0 { renamingLeaf = nil } }
            )) {
                TextField("Title", text: $renameDraft)
                Button("Save") {
                    let trimmed = renameDraft.trimmingCharacters(in: .whitespaces)
                    if let leaf = renamingLeaf, !trimmed.isEmpty {
                        store.renameLeaf(id: leaf.id, newTitle: trimmed)
                    }
                    renamingLeaf = nil
                }
                Button("Cancel", role: .cancel) { renamingLeaf = nil }
            }
            .sheet(item: Binding(
                get: { bindingLeafId.map(BindLeafIdentifier.init) },
                set: { bindingLeafId = $0?.id }
            )) { wrapper in
                BindLeafToBookSheet(leafId: wrapper.id)
                    .environment(store)
                    .presentationDetents([.large])
            }
            .onChange(of: isSearching) { _, isSearching in
                if !isSearching { leaveWhenClosed() }
            }
            .onAppear { applySearchBarTint() }
            .onChange(of: settings.cursorFollowsAccent) { _, _ in
                applySearchBarTint()
            }
            .onChange(of: settings.accentChoice) { _, _ in
                applySearchBarTint()
            }
            .onChange(of: settings.appearance) { _, _ in
                applySearchBarTint()
            }
        }
    }

    /// The iPhone's ✕ closes the field and stays on the emptied screen: the
    /// tab view no longer goes back to the tab the search was opened from.
    private func leaveWhenClosed() {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        Task {
            // ✕ empties the field just after closing it; opening a result
            // leaves the words there.
            try? await Task.sleep(for: .milliseconds(50))
            if query.isEmpty, !isSearching { composer.leaveSearch() }
        }
    }

    /// Tags to look into: a tap searches for one.
    @ViewBuilder
    private func tagSection(_ tags: [TagFfi]) -> some View {
        if !tags.isEmpty {
            Section {
                ForEach(tags, id: \.name) { tag in
                    Button { query = "#\(tag.name)" } label: {
                        HStack {
                            Label { Text(verbatim: tag.name) } icon: { Image(systemName: "number") }
                                .macAccentRowIcons()
                            Spacer()
                            Text(verbatim: "\(tag.leaves)")
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.pinkhaRowPress)
                    .accessibilityLabel(Text(verbatim: "#\(tag.name)"))
                    .accessibilityValue(Text("\(Int(tag.leaves)) leaves"))
                }
            } header: { SectionHeader(title: "Tags") }
        }
    }

    private func startRename(_ leaf: LeafMetaFfi) {
        renameDraft = leaf.titlePlain
        renamingLeaf = leaf
    }

    @MainActor
    private func applySearchBarTint() {
        let color: UIColor = settings.cursorFollowsAccent
            ? UIColor(settings.accentColor)
            : .white
        UISearchTextField.appearance().tintColor = color
    }
}

/// What the search results depend on: the settled query, and the library
/// state they were computed from.
struct SearchRefreshKey: Equatable {
    let query: String
    let generation: Int
}

// ── Search hit grouping ───────────────────────────────────────────────────────

/// One leaf plus every block-level hit that matched in it. Lets the
/// search UI show a single header per doc with multiple snippet previews
/// nested underneath instead of duplicating the doc row N times.
private struct LeafHitGroup {
    let doc: LeafMetaFfi
    let hits: [BlockSearchHitFfi]
}

/// Preserves first-seen order while grouping hits by `doc.id`. The Rust
/// backend returns hits leaf-by-leaf, depth-first within each
/// doc — keeping that order means the topmost match in the doc is the
/// first snippet shown.
private func groupHits(_ hits: [BlockSearchHitFfi]) -> [LeafHitGroup] {
    var order: [String] = []
    var bucket: [String: [BlockSearchHitFfi]] = [:]
    var docs: [String: LeafMetaFfi] = [:]
    for hit in hits {
        if bucket[hit.doc.id] == nil {
            order.append(hit.doc.id)
            docs[hit.doc.id] = hit.doc
        }
        bucket[hit.doc.id, default: []].append(hit)
    }
    return order.compactMap { id in
        guard let doc = docs[id], let arr = bucket[id] else { return nil }
        return LeafHitGroup(doc: doc, hits: arr)
    }
}

// ── Doc-hit section header ────────────────────────────────────────────────────

/// Non-interactive header for the per-doc grouping of block hits.
/// Surfaces the doc icon and title above its snippet rows; doesn't
/// own a NavigationLink because the snippets themselves are the
/// navigation targets.
private struct LeafHitSectionHeader: View {
    let doc: LeafMetaFfi

    public var body: some View {
        HStack(spacing: 10) {
            if let icon = doc.icon, !icon.isEmpty {
                IconView(icon: icon, textStyle: .body)
            } else {
                Image(systemName: "doc.text")
                    .font(.pinkha(.footnote).weight(.medium))
                    .foregroundStyle(.secondary)
            }
            Group {
                if doc.titlePlain.isEmpty { Text("Untitled") } else { Text(doc.titlePlain) }
            }
                .font(.pinkha(.caption).weight(.semibold))
                .textCase(.uppercase)
                .kerning(0.5)
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
        .padding(.top, 4)
    }
}

// ── Snippet row ───────────────────────────────────────────────────────────────

/// Single snippet row — owns exactly one NavigationLink (set by the
/// caller) so iOS's back-stack stays unambiguous. The matched tokens
/// in `hit.snippet` are bolded à la Notion.
private struct SnippetRow: View {
    let hit: BlockSearchHitFfi
    let query: String

    public var body: some View {
        Text(highlightedSnippet)
            .font(.pinkha(.subheadline))
            .foregroundStyle(.secondary)
            .lineLimit(3)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 2)
    }

    /// Bolds the span Rust matched. Rust folds accents and apostrophes, so
    /// `davoir` matches `d’avoir`; only it knows where — a client-side
    /// substring search would miss it. Offsets are Unicode scalars.
    private var highlightedSnippet: AttributedString {
        var attr = AttributedString(hit.snippet)
        let scalars = attr.unicodeScalars
        guard hit.matchLen > 0,
              let start = scalars.index(scalars.startIndex, offsetBy: Int(hit.matchStart),
                                        limitedBy: scalars.endIndex),
              let end = scalars.index(start, offsetBy: Int(hit.matchLen),
                                      limitedBy: scalars.endIndex)
        else { return attr }
        attr[start..<end].font = .subheadline.bold()
        attr[start..<end].foregroundColor = .primary
        return attr
    }
}
