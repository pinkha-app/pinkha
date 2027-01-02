import SwiftUI
import PinkhaFFI

// ── Store ─────────────────────────────────────────────────────────────────────

// `WorkspaceItem` moved to PinkhaCore (Phase 4A) so the UIKit bridge
// targets can reference it without depending on the app target. Same
// shape as before, only the home module changes.

/// Observable store that owns the `PinkhaApi` connection and the full library (leaves + books).
@MainActor
@Observable
public final class PinkhaStore {
    public var leaves: [LeafMetaFfi] = []
    /// Every leaf in the library regardless of where it's been filed —
    /// root-level, in a shelf, even nested as a child leaf. Used by the
    /// Recent strip and the Pinned section, which both surface activity
    /// across the whole library rather than just the "All" root list.
    public var allLeaves: [LeafMetaFfi] = []
    public var books: [BookMetaFfi] = []
    /// Cached shelves. **Must** sit in a tracked `@Observable` property
    /// so views that show shelves (`ShelvesSectionView`, `ShelfView`,
    /// the long-press "Move to…" submenu) re-evaluate when `load()`
    /// runs. Previously the accessors did direct FFI calls returning
    /// fresh arrays each time, which SwiftUI couldn't observe — the
    /// list never refreshed after a move until the view fully unmounted.
    public var shelves: [ShelfMetaFfi] = []
    public var errorMessage: String?
    /// `true` when the Inbox tab has at least one item awaiting the user's
    /// attention — flips the tab icon to `tray.badge.fill`. Wired manually
    /// for now (no real notification source yet); future imports / shared
    /// items / sync events can flip this.
    public var hasInboxNotification: Bool = false

    /// Ce que le relevé du lancement a conclu. Quand la bibliothèque a
    /// disparu depuis le lancement précédent, l'interface propose de
    /// restaurer un instantané au lieu de laisser l'utilisateur devant une
    /// bibliothèque vide sans explication.
    public var launchVerdict: LaunchVerdict?

    /// What the demo library created, under `--store-screenshots` only —
    /// the screenshots open its showcase leaf.
    public var demoLibrary: DemoLibraryFfi?

    /// Opened in place of the reader's library; the root view reconnects when
    /// it changes.
    public var inventedLibrary = InventedLibrary.chosen {
        didSet {
            InventedLibrary.chosen = inventedLibrary
            startsInventionAfresh = true
        }
    }
    /// Chosen again, an invented library starts from its first state; found at
    /// launch, it is as it was left.
    @ObservationIgnored private var startsInventionAfresh = false

    @ObservationIgnored public private(set) var api: PinkhaApi?

    /// Where the vault mode stands; `.classic` for the classic library
    /// (PHASE-2-VAULT-APP § 6).
    public private(set) var vaultStatus: VaultStatus = .classic
    /// Bumped by every `disconnect()`. The root view keys its tabs on it,
    /// so that nothing of one library (a pushed leaf, a cached view model)
    /// survives into the other: their ids mean nothing there.
    public private(set) var connectionID = 0
    /// The open vault's security scope, given back at `disconnect()`.
    @ObservationIgnored private var vaultAccess: VaultAccess?
    /// How a vault is opened from its key. Tests bring their own registry
    /// (temporary folders) instead of the app's.
    @ObservationIgnored public var vaultOpener: @Sendable (String) -> VaultOpening = { VaultOpener.open(key: $0) }

    /// True while the app is on a vault, or trying to open one. The
    /// classic library's own tools (imports, snapshots, backup) hide then:
    /// Rust refuses them on a vault (`InvalidOperation`).
    public var isVaultMode: Bool { vaultStatus != .classic }
    /// Bumped by every `load()`. Views that cache results derived from the
    /// library (Search) key their refresh on it: a rename, pin or compost
    /// made from their own context menu must not leave them showing the
    /// state from before.
    public private(set) var loadGeneration = 0

    public init() {}

    /// A store over an already-open library — for tests, which bring their
    /// own temporary database instead of going through `connect()`.
    public init(api: PinkhaApi) {
        self.api = api
        load()
    }

    /// All library items merged and sorted by most recently updated.
    public var items: [WorkspaceItem] {
        let leafItems = leaves.map { WorkspaceItem.leaf($0) }
        let dbs   = books.map { WorkspaceItem.book($0) }
        return (leafItems + dbs).sorted { $0.updatedAt > $1.updatedAt }
    }

    /// The N most recently updated items for the recent strip,
    /// where N is the user's `AppSettings.recentCount` (default 7,
    /// bounded 5–20). Caller supplies the count so PinkhaStore stays
    /// independent of `AppSettings`.
    public func recentItems(limit: Int) -> [WorkspaceItem] {
        Array(items.prefix(limit))
    }

    /// Opens the library `backend` names: the classic SQLite library
    /// (seeded under UI-test launch arguments), or a vault. UI tests and
    /// screenshots always run on the classic library.
    public func connect(backend: LibraryBackend = .classic) {
        guard api == nil, vaultStatus != .opening else { return }
        #if canImport(UIKit)
        if UITestLatePictureSeed.isOn {
            do {
                let seeded = try UITestLatePictureSeed.prepare()
                vaultOpener = seeded.opener
                openVault(key: seeded.key)
                return
            } catch { errorMessage = "\(error)" }
        }
        #endif
        if case .vault(let key) = backend, !Self.isEphemeralRun {
            openVault(key: key)
            return
        }
        vaultStatus = .classic
        connectClassic()
    }

    /// Closes the open library — classic or vault — and forgets everything
    /// read from it, so that `connect(backend:)` can open the other. The
    /// classic database is closed, never touched.
    public func disconnect() {
        connectionID &+= 1
        stopAssetPasses()
        VaultAssets.attach(nil)
        VaultAssets.arrivals.waiting = false
        vaultWatcher?.changes.setHandler(nil)
        vaultWatcher?.pause()
        vaultWatcher = nil
        api = nil
        vaultAccess?.close()
        vaultAccess = nil
        unavailableLeafIds = []
        conflictedLeafIds = []
        vaultChange = nil
        refreshing = false
        pendingRefresh = nil
        vaultStatus = .classic
        leaves = []
        allLeaves = []
        books = []
        shelves = []
        demoLibrary = nil
        launchVerdict = nil
        errorMessage = nil
        loadGeneration &+= 1
    }

    public static var isEphemeralRun: Bool {
        let args = ProcessInfo.processInfo.arguments
        return args.contains("--ui-test-data") || args.contains("--ui-test-clean")
            || args.contains("--store-screenshots") || args.contains("--ui-test-books")
            || InventedLibrary.chosen != nil
    }

    /// Resolves and reads the vault off the main thread (bookmarks,
    /// iCloud and the first pass are blocking), then takes the result
    /// back here — unless the user switched libraries meanwhile.
    private func openVault(key: String) {
        vaultStatus = .opening
        let connection = connectionID
        let opener = vaultOpener
        Task {
            let opening = await Task.detached(priority: .userInitiated) {
                opener(key)
            }.value
            guard connection == connectionID, api == nil else {
                if case .opened(_, let access, _) = opening { access.close() }
                return
            }
            switch opening {
            case .opened(let api, let access, let watcher):
                self.api = api
                openRecents(of: api) { try DatabaseLocation.recentsPath(forVault: key) }
                vaultAccess = access
                vaultStatus = .open(access.record)
                launchVerdict = LaunchCensus.recordVault(api: api, key: key)
                load()
                startWatching(watcher)
                VaultAssets.attach(api)
                keepAssetsInStep(catchUp: true)
            case .unreachable(let record, let failure):
                vaultStatus = .unreachable(record: record, failure: failure)
                launchVerdict = LaunchCensus.recordVaultUnreachable(key: key, reason: "\(failure)")
            }
        }
    }

    /// Opens the cards of the Recents tab. A failure leaves the tab empty and
    /// is reported; the library itself opens all the same.
    private func openRecents(of api: PinkhaApi, at path: () throws -> String) {
        do { try api.openRecents(path: path()) } catch { Observability.capture(error) }
    }

    /// The classic library: opens the SQLite book and seeds it when running
    /// under UI-test launch arguments.
    private func connectClassic() {
        tryCatch(into: &errorMessage) {
            // UI-test modes: ephemeral DB for reproducibility.
            let args = ProcessInfo.processInfo.arguments
            // `--store-screenshots` too: the App Store screenshots run on an
            // ephemeral database filled with invented content, never on the
            // author's library (PRO-164, `utilities/scripts/captures.sh`).
            // `--ui-test-books`: three seeded books on a library that outlives
            // a relaunch (the Books tab's sort is checked across one);
            // `--ui-test-books-reset` starts it, and the tab's sort, afresh.
            let booksTest = args.contains("--ui-test-books")
            let isUITest = args.contains("--ui-test-data") || args.contains("--ui-test-clean")
                || args.contains("--store-screenshots") || booksTest || inventedLibrary != nil
            // Application Support, not Documents — the database holds every
            // note in plaintext and Documents is exposed in the Files app by
            // `UIFileSharingEnabled`. `databasePath()` also relocates a
            // pre-existing database on the first launch after the move.
            let path: String
            if let inventedLibrary {
                path = try DatabaseLocation.inventedDatabasePath(inventedLibrary, reset: startsInventionAfresh)
                startsInventionAfresh = false
            } else if booksTest {
                let reset = args.contains("--ui-test-books-reset")
                if reset {
                    UserDefaults.standard.removeObject(forKey: "books.sortKey")
                    UserDefaults.standard.removeObject(forKey: "books.sortAsc")
                }
                path = try DatabaseLocation.uiTestBooksDatabasePath(reset: reset)
            } else {
                path = isUITest
                    ? try DatabaseLocation.ephemeralDatabasePath()
                    : try DatabaseLocation.databasePath()
            }
            // Mesurer le disque AVANT d'ouvrir la base : l'ouverture recrée
            // un fichier vide et effacerait l'indice qu'on cherche (PRO-146).
            // Pas sous test d'interface : une base éphémère n'a pas d'histoire.
            let dir = URL(fileURLWithPath: path).deletingLastPathComponent()
            let disk = isUITest ? nil : LaunchCensus.measureDisk(in: dir)
            api = try PinkhaApi(dbPath: path)
            if let api {
                openRecents(of: api) { DatabaseLocation.recentsPath(besideDatabase: path) }
            }
            if let disk, let api {
                launchVerdict = LaunchCensus.record(
                    api: api, disk: disk, containerID: LaunchCensus.containerID(in: dir))
            }
            if inventedLibrary != nil {
                if inventedLibrary == .demo, try api?.listLeaves().isEmpty == true { try plantDemo() }
                return
            }
            if args.contains("--ui-test-data") {
                _ = try api?.createLeaf(title: "Seeded Leaf 2")
                _ = try api?.createLeaf(title: "Seeded Leaf 1")
            }
            if isUITest, args.contains("--ui-test-pinned"), let api {
                for (title, icon) in [("Pinned wave", "🌊"), ("Pinned scroll", "📜"), ("Pinned plain, with a name too long for a single line", nil)] {
                    let id = try api.createLeaf(title: title)
                    try api.updateLeafIcon(id: id, icon: icon)
                    try api.setLeafPinned(id: id, pinned: true)
                }
            }
            if booksTest, let api, try api.listBooks().isEmpty {
                for title in ["Zèbre", "Abricot", "Été"] {
                    _ = try api.createBook(title: title)
                }
            }
            // A book whose leaves also show on the Library home: the page
            // turn from outside the book (issue #514).
            if isUITest, args.contains("--ui-test-book"), let api {
                try Self.seedUITestBook(api: api)
            }
            if isUITest, args.contains("--ui-test-properties"), let api {
                try Self.seedUITestProperties(api: api)
            }
            if isUITest, args.contains("--ui-test-shelf"), let api {
                try Self.seedUITestShelf(api: api)
            }
            if isUITest, args.contains("--ui-test-chained-books"), let api {
                try Self.seedUITestVolumes(api: api)
            }
            // Books made in the app, the way the author made his (#526).
            if isUITest, args.contains("--ui-test-book-kinds"), let api {
                try Self.seedUITestBookKinds(api: api)
            }
            if args.contains("--store-screenshots") {
                demoLibrary = try api?.seedDemoLibrary()
                if let api { try RecentsSeed.plantIfAsked(in: api) }
            }
            // Leaves long enough to scroll under the bars: the soft scroll
            // edge, and the leaf editor's inset loop, only show there.
            #if canImport(UIKit)
            if isUITest, args.contains("--ui-test-cover-menu") {
                try UITestCoverSeed.plant()
            }
            #endif
            if isUITest, args.contains("--ui-test-long-leaves"), let api {
                try Self.seedLongLeaves(api: api)
            }
            if isUITest, args.contains("--ui-test-nested-leaves"), let api {
                try Self.seedNestedLeaves(api: api)
            }
            if isUITest, args.contains("--ui-test-uneven-leaf"), let api {
                try Self.seedUnevenLeaf(api: api)
            }
            // --ui-test-clean: empty ephemeral DB, ideal for testing the empty state.
        }
        if api != nil { load() }
    }

    /// The invented leaves, and the Desk's cards among them.
    private func plantDemo() throws {
        guard let api else { return }
        demoLibrary = try api.seedDemoLibrary()
        try RecentsSeed.plantGroups(in: api)
    }

    /// « Seeded Book » with three bound leaves, « Page One » to « Page
    /// Three », shaped like a book made in the app: a Title column and the
    /// hidden page-link column the book views read.
    private static func seedUITestBook(api: PinkhaApi) throws {
        try seedBook("Seeded Book", leaves: ["Page One", "Page Two", "Page Three"], api: api)
    }

    /// « Journal », a book with one column of every kind a leaf shows, and
    /// « Tempo » in it, whose row leaves some of them empty (#673).
    private static func seedUITestProperties(api: PinkhaApi) throws {
        let bookId = try api.createBook(title: "Journal")
        func add(_ name: String, _ type: String) throws -> String {
            let id = UUID().uuidString.lowercased()
            try api.addProperty(bookId: bookId, propertyJson: #"{"id":"\#(id)","name":"\#(name)","type_":\#(type)}"#)
            return id
        }
        _ = try add("Name", #""Title""#)
        _ = try add("__pinkha_page__", #""Text""#)
        let publication = try add("Publication", #""Date""#)
        let topics = try add("Topics", #"{"SelectionMultiple":["Time","Trust","Silence","Listening to the still small voice"]}"#)
        _ = try add("Mood", #"{"Selection":["Calm","Bright"]}"#)
        let summary = try add("Summary", #""Text""#)
        _ = try add("Rating", #""Number""#)
        _ = try add("Source", #""Url""#)
        _ = try add("Reviewed", #""Checkbox""#)
        try api.updatePropertyOption(bookId: bookId, propertyId: topics, option: "Trust", newName: "Trust", color: "purple")
        let cells = """
        {"\(publication)":{"Date":"2019-09-30T12:09:00.000Z"},"\(topics)":{"SelectionMultiple":["Time","Trust"]},
         "\(summary)":{"Text":"A long walk, and what it teaches about waiting for the right moment."}}
        """
        let leafId = try api.createLeafInBook(bookId: bookId, title: "Tempo", valuesJson: cells)
        try addParagraphs(to: leafId, api: api)
    }

    /// « Seeded Shelf », holding a sub-shelf and three leaves.
    private static func seedUITestShelf(api: PinkhaApi) throws {
        let shelf = try api.createShelf(name: "Seeded Shelf", parentId: nil)
        _ = try api.createShelf(name: "Inner Shelf", parentId: shelf.id)
        for title in ["Shelved One", "Shelved Two", "Shelved Three"] {
            let leaf = try api.createLeaf(title: title)
            try api.moveLeafToShelf(leafId: leaf, shelfId: shelf.id)
        }
    }

    /// Three books to link to one another, not linked yet: « Volume One »,
    /// « Volume Two » and « Volume Three », two leaves each (#545).
    /// `--ui-test-linked-books` makes the second follow the first.
    private static func seedUITestVolumes(api: PinkhaApi) throws {
        let ids = try ["One", "Two", "Three"].map { number in
            try seedBook("Volume \(number)", leaves: ["\(number) Start", "\(number) End"], api: api)
        }
        if ProcessInfo.processInfo.arguments.contains("--ui-test-linked-books") {
            try api.linkBooks(firstId: ids[0], secondId: ids[1])
        }
    }

    @discardableResult
    private static func seedBook(_ title: String, leaves: [String], api: PinkhaApi) throws -> String {
        let bookId = try api.createBook(title: title)
        let columns = [("Name", "\"Title\""), ("__pinkha_page__", "\"Text\"")]
        for (name, type) in columns {
            let id = UUID().uuidString.lowercased()
            try api.addProperty(
                bookId: bookId,
                propertyJson: "{\"id\":\"\(id)\",\"name\":\"\(name)\",\"type_\":\(type)}")
        }
        // In reading order: the book's default view, unsorted, keeps it.
        for title in leaves {
            _ = try api.createLeafInBook(bookId: bookId, title: title, valuesJson: "{}")
        }
        return bookId
    }

    /// « Long Leaf » and « Long Covered Leaf », forty paragraphs each, the
    /// second under a cover — about three screens of text.
    private static func seedLongLeaves(api: PinkhaApi) throws {
        for (title, cover) in [("Long Leaf", nil), ("Long Covered Leaf", "cover.clay")] as [(String, String?)] {
            let id = try api.createLeaf(title: title)
            if let cover { try api.updateLeafCover(id: id, cover: cover) }
            try addParagraphs(to: id, api: api)
        }
    }

    /// « Uneven Leaf »: paragraphs of one to eight sentences. The list guesses
    /// the height of the rows it has not drawn, and is far off with these.
    private static func seedUnevenLeaf(api: PinkhaApi) throws {
        let id = try api.createLeaf(title: "Uneven Leaf")
        for n in 1...60 {
            let sentences = Array(repeating: "The light moved slowly across the page.", count: 1 + n * 5 % 8)
            let text = "Paragraph \(n). " + sentences.joined(separator: " ")
            try addBlock(.text([InlineTextFfi(content: text, styles: [])]), to: id, api: api)
        }
    }

    /// « Outer Leaf », which opens with a block for « Inner Leaf » and two links
    /// to « Loose Leaf » (one as the Notion import writes them), and « Loose
    /// Leaf »: the last two under names longer than any navigation bar.
    private static func seedNestedLeaves(api: PinkhaApi) throws {
        let outer = try api.createLeaf(title: "Outer Leaf")
        let inner = try api.createLeaf(title: "Inner Leaf, whose name is far too long for the bar of a telephone")
        try api.updateLeafParent(leafId: inner, newParentLeafId: outer)
        try addBlock(.leaf(id: inner), to: outer, api: api)
        let loose = try api.createLeaf(title: "Loose Leaf, whose name is far too long for the bar of a telephone")
        try addBlock(.leaf(id: loose), to: outer, api: api)
        try addBlock(.embed(url: "pinkha://leaf/\(loose)"), to: outer, api: api)
        for leaf in [outer, inner, loose] { try addParagraphs(to: leaf, api: api) }
    }

    private static func addParagraphs(to leafId: String, api: PinkhaApi) throws {
        for n in 1...40 {
            let text = "Paragraph \(n). The light moved slowly across the page while the words kept their place."
            try addBlock(.text([InlineTextFfi(content: text, styles: [])]), to: leafId, api: api)
        }
    }

    private static func addBlock(_ content: BlockContentFfi, to leafId: String, api: PinkhaApi) throws {
        _ = try api.addBlock(
            leafId: leafId, blockContentJson: String(decoding: JSONEncoder().encode(content), as: UTF8.self))
    }

    /// Two books made in the app rather than imported, with no page-link
    /// column — their rows know their leaf through `leaf_id` only:
    ///
    /// - « Bound Book »: « Made Here » created in the book, « Filed Here »
    ///   bound to it from the Library, with a « Mood » cell no other book
    ///   has a column for;
    /// - « Same Day Book »: « Dawn », « Noon », « Dusk » created in that
    ///   order, bound Dusk, Dawn, Noon, all published on the bare day
    ///   2026-12-15 — the batch whose order the Published sort must settle.
    private static func seedUITestBookKinds(api: PinkhaApi) throws {
        /// Adds the Name column; returns its id.
        func titleColumn(_ bookId: String) throws -> String {
            let id = UUID().uuidString.lowercased()
            try api.addProperty(
                bookId: bookId, propertyJson: "{\"id\":\"\(id)\",\"name\":\"Name\",\"type_\":\"Title\"}")
            return id
        }
        /// The Name cell « Bind to book » fills with the leaf's title.
        func named(_ title: String, column: String) -> String {
            "{\"\(column)\":{\"Title\":[{\"content\":\"\(title)\",\"styles\":[]}]}}"
        }
        let bound = try api.createBook(title: "Bound Book")
        _ = try titleColumn(bound)
        _ = try api.createLeafInBook(bookId: bound, title: "Made Here", valuesJson: "{}")
        let filed = try api.createLeaf(title: "Filed Here")
        let mood = UUID().uuidString.lowercased()
        try api.addProperty(
            bookId: bound, propertyJson: "{\"id\":\"\(mood)\",\"name\":\"Mood\",\"type_\":\"Text\"}")
        _ = try api.attachLeafToBook(
            bookId: bound, leafId: filed, valuesJson: "{\"\(mood)\":{\"Text\":\"Calm\"}}")

        let sameDay = try api.createBook(title: "Same Day Book")
        let sameDayName = try titleColumn(sameDay)
        var leaves: [String: String] = [:]
        for title in ["Dawn", "Noon", "Dusk"] {
            leaves[title] = try api.createLeaf(title: title)
            // Creation instants that cannot collide.
            Thread.sleep(forTimeInterval: 0.01)
        }
        for title in ["Dusk", "Dawn", "Noon"] {
            guard let leaf = leaves[title] else { continue }
            let entry = try api.attachLeafToBook(
                bookId: sameDay, leafId: leaf, valuesJson: named(title, column: sameDayName))
            try api.updateEntryPublishedAt(bookId: sameDay, entryId: entry, newPublishedAt: "2026-12-15")
        }

        // « Written Book » (#528): leaves written on different days, filed
        // the same day in the reverse order, their publish dates set on the
        // leaves afterwards — the book must sort by the leaves' dates.
        let written = try api.createBook(title: "Written Book")
        let writtenName = try titleColumn(written)
        var pages: [(String, String)] = []
        for (title, day) in [("Robot", "2026-12-12"), ("De Dieu", "2026-12-14"), ("J'avais", "2026-12-15")] {
            pages.append((try api.createLeaf(title: title), day))
        }
        for (leaf, _) in pages.reversed() {
            let title = try api.getLeafMeta(id: leaf).titlePlain
            _ = try api.attachLeafToBook(
                bookId: written, leafId: leaf, valuesJson: named(title, column: writtenName))
        }
        for (leaf, day) in pages {
            try api.updateLeafPublishedAt(id: leaf, newPublishedAt: day)
        }
    }

    /// Opens a `.pinkha` file someone sent: imports it as a fresh copy at
    /// the library root, reloads, and returns the copy's id so the caller
    /// can open it. `nil` (with `errorMessage` set) when the file is refused.
    public func openSharedLeaf(at url: URL) -> String? {
        guard let api else { return nil }
        let id = tryCatch(into: &errorMessage) { try LeafSharing.importBundle(api: api, from: url) }
        load()
        return id
    }

    /// Bumped by every « Apply to all leaves »: open editors watch it to
    /// drop, in memory, the theme and settings the library just dropped.
    public private(set) var renderingResetCount = 0

    /// « Apply to all leaves »: every leaf drops its own theme and reader
    /// settings, in one Rust call, and follows the app-wide default (set by
    /// the caller beforehand). Returns how many leaves had their own.
    ///
    /// The count is bumped even when the call fails: on a vault, leaves are
    /// rewritten one by one, and those already reset must re-render.
    @discardableResult
    public func resetAllLeafRendering() -> UInt32? {
        guard let api else { return nil }
        let count = tryCatch(into: &errorMessage) { try api.resetAllLeafRendering() }
        renderingResetCount += 1
        load()
        return count
    }

    /// Refreshes leaves and books from the SQLite store. Loads both
    /// `leaves` (root-only — drives the "All" section in the home view)
    /// and `allLeaves` (every leaf regardless of filing — drives the
    /// Recent strip and the Pinned section), in addition to books.
    public func load() {
        // One FFI crossing for all four lists, not four.
        //
        // Beyond the cost — `load()` runs after every mutation, from about
        // twenty call sites — four separate reads could observe four
        // different states of the database if a write landed between them,
        // yielding a shelf list that disagreed with the leaves said to be
        // filed in it.
        guard let snapshot = tryCatch(into: &errorMessage, { try api?.librarySnapshot() }),
              let snapshot
        else { return }
        leaves    = snapshot.rootLeaves
        allLeaves = snapshot.allLeaves
        books     = snapshot.books
        shelves   = snapshot.shelves
        if api?.isVault() == true {
            // Placeholders: listed, greyed out, never lost (§ 3.2).
            let ghosts = (try? api?.vaultUnavailableLeaves()) ?? []
            unavailableLeafIds = Set(ghosts)
            // iCloud conflict versions waiting for a choice (§ 4.2).
            let conflicted = (try? api?.vaultConflictedLeaves()) ?? []
            conflictedLeafIds = Set(conflicted)
        }
        loadGeneration &+= 1
    }

    // MARK: - Vault changes (PHASE-2-VAULT-APP § 3.4)

    /// Leaves whose file is an iCloud placeholder: shown greyed out.
    public private(set) var unavailableLeafIds: Set<String> = []
    /// Leaves whose file has iCloud conflict versions nobody chose
    /// between: a dot on their row, a pill in their editor (§ 4.2).
    public private(set) var conflictedLeafIds: Set<String> = []

    /// A vault leaf's file: its absolute URL (for `NSFileVersion`) and its
    /// vault path (for `refresh_vault`). `nil` outside a vault.
    public func vaultFile(ofLeaf id: String) -> (url: URL, path: String)? {
        guard let root = vaultAccess?.root,
              let path = (try? api?.vaultLeafPath(id: id)) ?? nil
        else { return nil }
        return (root.appendingPathComponent(path), path)
    }

    /// An opened leaf's file is read again for its state: a `stat` asks
    /// iCloud afresh, so a conflict that came while the app was away shows
    /// on the editor without waiting for the sweep (§ 3.7). Cheap — one
    /// file — and nothing happens when the file did not change.
    public func recheckVaultLeaf(_ id: String) {
        guard let file = vaultFile(ofLeaf: id) else { return }
        refreshVault(.paths([file.path]))
    }

    /// The open vault's key and folder — what its snapshots are named after
    /// and must stay outside of. `nil` on the classic library.
    public var openVault: (key: String, root: URL)? {
        guard case .open(let record) = vaultStatus, let root = vaultAccess?.root else { return nil }
        return (record.key, root)
    }

    /// The presenter of the open vault, for coordinators the app makes
    /// outside `CoordinatedVaultFiles` (conflict resolution).
    public var vaultPresenter: VaultPresenter? { vaultWatcher?.presenter }

    /// The last refresh that touched something: the ids it gave, and a
    /// counter so that the same ids twice still read as a change. Open
    /// editors watch it to reload what changed under them (§ 3.5).
    public struct VaultChange: Equatable, Sendable {
        public let generation: Int
        public let leafIds: Set<String>
    }
    public private(set) var vaultChange: VaultChange?

    /// Whether this device has taken in the others' since it came to the
    /// front; see `PinkhaStore+Mirror`.
    public var mirrorIsCurrent = false
    /// Counts the times another device's preferences were written here.
    public internal(set) var mirroredPreferencesGeneration = 0
    @ObservationIgnored var isMirroring = false
    @ObservationIgnored var forgottenPreferences: [String] = []

    @ObservationIgnored private var vaultWatcher: VaultWatcher?
    @ObservationIgnored private var refreshing = false
    @ObservationIgnored private var pendingRefresh: VaultChangeBatch?

    private func startWatching(_ watcher: VaultWatcher) {
        vaultWatcher = watcher
        let connection = connectionID
        // The handler runs on the change queue: it only hops here, never
        // calls Rust from there (§ 1.5, rule 5).
        watcher.changes.setHandler { [weak self] batch in
            Task { @MainActor in
                guard let self, self.connectionID == connection else { return }
                self.refreshVault(batch)
            }
        }
        watcher.resume()
    }

    /// The app comes back, or goes away. Back: the presenter returns, and
    /// the whole vault is read again — nothing that happened meanwhile was
    /// notified. Away: the presenter leaves (§ 3.4, cycle of the presenter).
    public func vaultScenePhaseChanged(isActive: Bool) {
        guard let watcher = vaultWatcher else { return }
        if isActive {
            let wasActive = watcher.isActive
            watcher.resume()
            if !wasActive {
                refreshVault(.everything)
                keepAssetsInStep(catchUp: true)
            }
        } else {
            watcher.pause()
            stopAssetPasses()
        }
    }

    @ObservationIgnored private var assetPasses: Task<Void, Never>?

    /// Shares what `_assets/` lacks (`catchUp`) and brings what the device
    /// lacks, off the main thread; while iCloud still downloads some files,
    /// passes again after each of `VaultAssets.retryDelays`. A new call
    /// replaces the running one: there is never more than one.
    public func keepAssetsInStep(catchUp: Bool) {
        guard let api, api.isVault() else { return }
        assetPasses?.cancel()
        let connection = connectionID
        assetPasses = Task {
            var delays = VaultAssets.retryDelays[...]
            var catchUp = catchUp
            while true {
                let firstCatchUp = catchUp
                let outcome = await Task.detached(priority: .utility) {
                    Result { try VaultAssets.pass(api, catchUp: firstCatchUp) }
                }.value
                catchUp = false
                guard !Task.isCancelled, connection == connectionID else { return }
                let arrivals = VaultAssets.arrivals
                switch outcome {
                case .success(let pass):
                    let failed = pass.arrivals.failed + (pass.catchUp?.failed ?? 0)
                    if failed > 0 {
                        // Passed over, not fatal: the others went on, and
                        // the next pass tries these again. Counted, never named.
                        VaultRegistry.log.error("vault assets: \(failed, privacy: .public) file(s) could not be copied")
                    }
                    if pass.arrivals.fetched > 0 { arrivals.generation &+= 1 }
                    arrivals.waiting = pass.arrivals.onTheirWay > 0
                case .failure(let error):
                    // The next return to the app passes again.
                    VaultRegistry.log.error("vault assets pass failed: \(String(describing: error), privacy: .public)")
                    return
                }
                guard arrivals.waiting, let delay = delays.popFirst() else { return }
                try? await Task.sleep(for: delay)
                guard !Task.isCancelled else { return }
            }
        }
    }

    private func stopAssetPasses() {
        assetPasses?.cancel()
        assetPasses = nil
    }

    /// Catches the index up with the files, off the main thread, one
    /// refresh at a time: a batch arriving meanwhile waits, merged with the
    /// others, for the running one to end.
    public func refreshVault(_ batch: VaultChangeBatch) {
        guard let api, api.isVault() else { return }
        if refreshing {
            pendingRefresh = Self.merge(pendingRefresh, batch)
            return
        }
        refreshing = true
        let connection = connectionID
        Task {
            let outcome = await Task.detached(priority: .utility) { () -> Result<[String], Error> in
                Result { try api.refreshVault(paths: batch.refreshArgument) }
            }.value
            guard connection == connectionID else { return }
            refreshing = false
            switch outcome {
            case .success(let ids):
                if !ids.isEmpty || batch == .everything { load() }
                // Another device's leaves may name files this one lacks.
                if !ids.isEmpty { keepAssetsInStep(catchUp: false) }
                if !ids.isEmpty {
                    vaultChange = VaultChange(generation: (vaultChange?.generation ?? 0) &+ 1, leafIds: Set(ids))
                }
            case .failure(let error):
                // The next signal, or the next return to the app, retries.
                VaultRegistry.log.error("vault refresh failed: \(String(describing: error), privacy: .public)")
            }
            if let next = pendingRefresh {
                pendingRefresh = nil
                refreshVault(next)
            }
        }
    }

    /// Two batches as one: anything with `everything` is everything.
    nonisolated static func merge(_ a: VaultChangeBatch?, _ b: VaultChangeBatch) -> VaultChangeBatch {
        switch (a, b) {
        case (nil, _): return b
        case (.everything?, _), (_, .everything): return .everything
        case (.paths(let x)?, .paths(let y)): return .paths(Array(Set(x).union(y)).sorted())
        }
    }

    /// Same shape as `items` but built from `allLeaves` instead of just
    /// the root-level `leaves`. Used by the Recent strip, which must
    /// surface activity from any location — including leaves currently
    /// filed in a shelf.
    public var allItems: [WorkspaceItem] {
        let leafItems = allLeaves.map { WorkspaceItem.leaf($0) }
        let dbs   = books.map { WorkspaceItem.book($0) }
        return (leafItems + dbs).sorted { $0.updatedAt > $1.updatedAt }
    }

    /// Pinned leaves across the entire library. Sorted by
    /// `manualOrder` ascending when set (the user has manually
    /// reordered them via drag&drop), falling back to `pinnedAt`
    /// descending otherwise. Mixed states stay stable : pins with a
    /// manual index always sort before pins without one, so newly
    /// pinned leaves slot at the end of the manual list and can then
    /// be dragged into place.
    public var pinnedLeaves: [LeafMetaFfi] {
        let pinned = allLeaves.filter { ($0.pinnedAt ?? "").isEmpty == false }
        return pinned.sorted { a, b in
            switch (a.manualOrder, b.manualOrder) {
            case (let lhs?, let rhs?): return lhs < rhs
            case (_?, nil):            return true
            case (nil, _?):            return false
            case (nil, nil):           return (a.pinnedAt ?? "") > (b.pinnedAt ?? "")
            }
        }
    }

    /// Pins or unpins a leaf. `true` adds it to the home view's PINNED
    /// section ; `false` removes it. Reloads after the write so the
    /// section's visibility updates instantly.
    public func setLeafPinned(leafId: String, pinned: Bool) {
        tryCatch(into: &errorMessage) {
            try api?.setLeafPinned(id: leafId, pinned: pinned)
        }
        load()
    }

    /// Persists a new manual order for `orderedIds` — first id gets
    /// `manual_order = 0`, second gets 1, etc. Called by the
    /// drag-and-drop reorder UI (Pinned section, "Manual" sort mode
    /// in All section).
    public func setLeavesManualOrder(orderedIds: [String]) {
        tryCatch(into: &errorMessage) {
            try api?.setLeavesManualOrder(orderedIds: orderedIds)
        }
        load()
    }

    /// Persists a new manual order for shelves. Parallel to
    /// `setLeavesManualOrder` — first id gets `manual_order = 0`, etc.
    /// Used by the SHELVES section drag-and-drop reorder.
    public func setShelvesManualOrder(orderedIds: [String]) {
        tryCatch(into: &errorMessage) {
            try api?.setShelvesManualOrder(orderedIds: orderedIds)
        }
        load()
    }

    /// The books in the Books tab's order, sorted by Rust. Reads `books`
    /// first so a view calling this from `body` redraws after each `load()`.
    /// A failed read falls back to the snapshot's order rather than to an
    /// empty list, and sets nothing: this runs during a view update.
    public func sortedBooks(by key: BookSortKeyFfi, ascending: Bool) -> [BookMetaFfi] {
        let snapshot = books
        guard let api, !snapshot.isEmpty else { return snapshot }
        return (try? api.listBooksSorted(key: key, ascending: ascending)) ?? snapshot
    }

    /// Persists the Books tab's manual order — first id first — and reloads.
    public func setBooksManualOrder(orderedIds: [String]) {
        tryCatch(into: &errorMessage) {
            try api?.setBooksManualOrder(orderedIds: orderedIds)
        }
        load()
    }

    /// Direct child leaves of a given parent leaf. Used by the leaf
    /// view to surface sub-pages even when they aren't placed inline as
    /// `BlockContent::Page` blocks yet.
    public func childLeaves(of parentLeafId: String) -> [LeafMetaFfi] {
        guard let api else { return [] }
        return (try? api.listChildLeaves(parentLeafId: parentLeafId)) ?? []
    }

    /// Moves a leaf under another parent leaf, or to root when
    /// `newParentLeafId` is `nil`.
    public func moveLeafToParent(leafId: String, newParentLeafId: String?) {
        tryCatch(into: &errorMessage) {
            try api?.updateLeafParent(leafId: leafId, newParentLeafId: newParentLeafId)
        }
        load()
    }

    /// Creates a new leaf at the library root and reloads.
    /// Context-aware overloads (shelf / inside a doc / with a
    /// `StandaloneStyle`) live in `PinkhaStore+Composer.swift` in the
    /// Library layer so PinkhaCore stays independent of the
    /// feature-layer `Composer.CreationContext` and
    /// `StandaloneStyle` types.
    public func create(title: String) {
        guard let api else { return }
        tryCatch(into: &errorMessage) {
            _ = try api.createLeaf(title: title)
        }
        load()
    }

    /// Creates a new book at the library root and reloads. See
    /// `create(title:)` for the rationale; the context-aware overload
    /// lives in the Library-layer extension.
    public func createBook(title: String) {
        guard let api else { return }
        tryCatch(into: &errorMessage) {
            _ = try api.createBook(title: title)
        }
        load()
    }

    /// Renames a leaf (updates its title) and reloads so the home
    /// list reflects the new value.
    public func renameLeaf(id: String, newTitle: String) {
        if tryCatch(into: &errorMessage, {
            try api?.updateLeafTitle(id: id, newTitle: newTitle)
        }) != nil {
            load()
        }
    }

    /// Soft-deletes a leaf by id and reloads.
    public func delete(id: String) {
        if tryCatch(into: &errorMessage, { try api?.deleteLeaf(id: id) }) != nil {
            load()
        }
    }

    /// Soft-deletes a mixed selection — the "Delete (N)" bulk action.
    ///
    /// One FFI call and one `load()`, not N of each: the previous loop in
    /// Swift reloaded the whole library after every single item, so a
    /// hundred-item selection paid a hundred full library reads and a
    /// hundred `@Observable` mutation storms for one user gesture.
    ///
    /// Returns how many items were actually removed. Ids that had already
    /// disappeared (a cascade from a book, another device) are skipped by
    /// Rust rather than failing the batch.
    @discardableResult
    public func deleteItems(leafIds: [String], bookIds: [String], shelfIds: [String] = []) -> Int {
        let n = tryCatch(into: &errorMessage) {
            try api?.deleteItems(leafIds: leafIds, bookIds: bookIds, shelfIds: shelfIds).affected ?? 0
        } ?? 0
        load()
        return Int(n)
    }

    /// Restores a mixed selection out of Compost. See `deleteItems`.
    @discardableResult
    public func restoreItems(leafIds: [String], bookIds: [String], shelfIds: [String] = []) -> Int {
        let n = tryCatch(into: &errorMessage) {
            try api?.restoreItems(leafIds: leafIds, bookIds: bookIds, shelfIds: shelfIds).affected ?? 0
        } ?? 0
        load()
        return Int(n)
    }

    /// Permanently removes a mixed selection. See `deleteItems`.
    @discardableResult
    public func purgeItems(leafIds: [String], bookIds: [String], shelfIds: [String] = []) -> Int {
        let n = tryCatch(into: &errorMessage) {
            try api?.purgeItems(leafIds: leafIds, bookIds: bookIds, shelfIds: shelfIds).affected ?? 0
        } ?? 0
        load()
        return Int(n)
    }

    /// Soft-deletes all leaves and reloads.
    public func deleteAll() {
        if tryCatch(into: &errorMessage, { try api?.deleteAllLeaves() }) != nil {
            load()
        }
    }

    /// Soft-deletes all books and reloads.
    public func deleteAllBooks() {
        if tryCatch(into: &errorMessage, { try api?.deleteAllBooks() }) != nil {
            load()
        }
    }

    /// Soft-deletes all shelves (orphan contents fall back to root).
    /// Used by the "Delete all" flow so a clean wipe includes shelves.
    public func deleteAllShelves() {
        if tryCatch(into: &errorMessage, { try api?.deleteAllShelves() }) != nil {
            load()
        }
    }

    /// Soft-deletes a book AND every leaf its rows are backed
    /// by — the "Delete book & its pages" path of the delete dialog.
    /// Returns the number of leaves trashed alongside the book.
    @discardableResult
    public func deleteBookCascade(id: String) -> Int {
        let n = tryCatch(into: &errorMessage) { try api?.deleteBookCascade(id: id) ?? 0 } ?? 0
        load()
        return Int(n)
    }

    /// Restores a soft-deleted book AND every leaf its rows are
    /// backed by — the "Restore book & its pages" path of the
    /// restore dialog. Returns the number of leaves restored.
    @discardableResult
    public func restoreBookCascade(id: String) -> Int {
        let n = tryCatch(into: &errorMessage) { try api?.restoreBookCascade(id: id) ?? 0 } ?? 0
        load()
        return Int(n)
    }

    /// Soft-deletes a book by id and reloads.
    public func deleteBook(id: String) {
        if tryCatch(into: &errorMessage, { try api?.deleteBook(id: id) }) != nil {
            load()
        }
    }

    /// Returns leaves whose title matches `query` (case-insensitive).
    public func search(query: String) -> [LeafMetaFfi] {
        guard !query.isEmpty, let api else { return [] }
        return (try? api.searchLeaves(query: query)) ?? []
    }

    /// Runs all available search axes in a single FFI call : titles + block
    /// content for leaves, plus book titles and shelf names. The
    /// leaf-axis deduplication (a doc matching both title and content
    /// shows up once, in the title hits) happens on the Rust side.
    public func superSearch(query: String) -> SuperSearchResults {
        guard !query.isEmpty, let api else { return .empty }
        return Self.superSearch(query: query, in: api)
    }

    /// The same, with the screen left free meanwhile.
    public func superSearchInBackground(query: String) async -> SuperSearchResults {
        guard !query.isEmpty, let api else { return .empty }
        return await Task.detached(priority: .userInitiated) {
            Self.superSearch(query: query, in: api)
        }.value
    }

    public func tagsInBackground() async -> [TagFfi] {
        guard let api else { return [] }
        return await Task.detached(priority: .userInitiated) { (try? api.listTags()) ?? [] }.value
    }

    nonisolated private static func superSearch(query: String, in api: PinkhaApi) -> SuperSearchResults {
        guard let results = try? api.superSearch(query: query) else { return .empty }
        return SuperSearchResults(
            leavesByTitle: results.leavesByTitle,
            leavesByContent: results.leavesByContent,
            books: results.books,
            shelves: results.shelves,
            tags: results.tags
        )
    }

    public func listTags() -> [TagFfi] {
        (try? api?.listTags()) ?? []
    }

    /// Bundle of search results across every library surface. Empty
    /// arrays mean "no match in that category" — callers use the per-
    /// section count to decide whether to render the section.
    public struct SuperSearchResults: Sendable {
        public let leavesByTitle: [LeafMetaFfi]
        public let leavesByContent: [BlockSearchHitFfi]
        public let books: [BookMetaFfi]
        public let shelves: [ShelfMetaFfi]
        public let tags: [TagFfi]

        public var isEmpty: Bool {
            leavesByTitle.isEmpty
                && leavesByContent.isEmpty
                && books.isEmpty
                && shelves.isEmpty
                && tags.isEmpty
        }

        public static let empty = SuperSearchResults(
            leavesByTitle: [],
            leavesByContent: [],
            books: [],
            shelves: [],
            tags: []
        )
    }

    // ── Shelves ───────────────────────────────────────────────────────────────

    /// Returns the cached shelves array. Reads from the `@Observable`
    /// `shelves` property so SwiftUI views that call this re-evaluate
    /// when `load()` refreshes the cache after a move/rename/delete.
    public func listShelves() -> [ShelfMetaFfi] {
        shelves
    }

    /// Creates a shelf and reloads.
    @discardableResult
    public func createShelf(name: String, parentId: String? = nil) -> ShelfMetaFfi? {
        guard let api else { return nil }
        // Trim before persisting: callers validate against the trimmed
        // string but used to pass the raw one, so " Work " landed in the
        // database with its padding.
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let shelf = tryCatch(into: &errorMessage) {
            try api.createShelf(name: trimmed, parentId: parentId)
        }
        // Refresh — this method is the only mutation in the store that
        // didn't, despite its doc comment claiming otherwise. Two of the
        // three call sites compensated with their own `load()`; the third
        // (the root SHELVES section) didn't, so creating the very first
        // shelf left `shelves` empty and the whole section — including the
        // button just used — disappeared until an unrelated mutation
        // happened to refresh.
        if shelf != nil { load() }
        return shelf
    }

    /// Renames a shelf and reloads.
    public func renameShelf(id: String, newName: String) {
        tryCatch(into: &errorMessage) { try api?.renameShelf(id: id, newName: newName) }
        load()
    }

    /// Sets or clears a shelf's emoji icon and reloads.
    public func updateShelfIcon(id: String, icon: String?) {
        tryCatch(into: &errorMessage) { try api?.updateShelfIcon(id: id, icon: icon) }
        load()
    }

    /// Deletes a shelf (orphaned docs move to root) and reloads.
    public func deleteShelf(id: String) {
        tryCatch(into: &errorMessage) { try api?.deleteShelf(id: id) }
        load()
    }

    /// Cascade delete : trashes the shelf with every leaf filed
    /// inside it AND every sub-shelf recursively. Returns the count
    /// of leaves trashed alongside so the caller can surface a
    /// confirmation toast.
    @discardableResult
    public func deleteShelfCascade(id: String) -> UInt32 {
        var deleted: UInt32 = 0
        tryCatch(into: &errorMessage) {
            deleted = try api?.deleteShelfCascade(id: id) ?? 0
        }
        load()
        return deleted
    }

    /// Moves a leaf into a shelf (or to root when `shelfId` is nil) and reloads.
    public func moveLeafToShelf(leafId: String, shelfId: String?) {
        tryCatch(into: &errorMessage) { try api?.moveLeafToShelf(leafId: leafId, shelfId: shelfId) }
        load()
    }

    /// Moves a shelf under another shelf (or to root when `newParentId` is nil)
    /// and reloads. Used by the shelf-in-shelf UI.
    public func moveShelf(id: String, newParentId: String?) {
        tryCatch(into: &errorMessage) { try api?.moveShelfTo(id: id, newParentId: newParentId) }
        load()
    }

    /// Returns the direct children of `parentId` (`nil` = root-level shelves).
    /// Filters the cached `shelves` array so SwiftUI tracks the read
    /// and re-evaluates views when `load()` refreshes the cache —
    /// fixes the "shelf doesn't disappear from root after Move to…"
    /// re-render bug we hit with the previous direct-FFI accessor.
    public func childShelves(of parentId: String?) -> [ShelfMetaFfi] {
        shelves.filter { $0.parentId == parentId }
    }

    /// Returns leaves in the given shelf (`nil` = root level). Filters
    /// the cached `allLeaves` array so SwiftUI tracks the read and
    /// re-evaluates views when `load()` refreshes the cache — same
    /// fix as `childShelves(of:)`.
    public func documentsInShelf(shelfId: String?) -> [LeafMetaFfi] {
        allLeaves.filter { $0.shelfId == shelfId && ($0.parentLeafId ?? "").isEmpty }
    }

    // ── Trash (soft-deleted items) ────────────────────────────────────────────

    /// Returns the trashed leaves (newest-deleted first).
    public func listDeletedLeaves() -> [LeafMetaFfi] {
        guard let api else { return [] }
        return (try? api.listDeletedLeaves()) ?? []
    }

    /// Returns the trashed books.
    public func listDeletedBooks() -> [BookMetaFfi] {
        guard let api else { return [] }
        return (try? api.listDeletedBooks()) ?? []
    }

    /// Returns the trashed shelves.
    public func listDeletedShelves() -> [ShelfMetaFfi] {
        guard let api else { return [] }
        return (try? api.listDeletedShelves()) ?? []
    }

    /// Restores a soft-deleted leaf.
    public func restoreLeaf(id: String) {
        tryCatch(into: &errorMessage) { try api?.restoreLeaf(id: id) }
        load()
    }

    /// Permanently deletes a soft-deleted leaf.
    public func purgeLeaf(id: String) {
        tryCatch(into: &errorMessage) { try api?.purgeLeaf(id: id) }
    }

    /// Restores a soft-deleted book.
    public func restoreBook(id: String) {
        tryCatch(into: &errorMessage) { try api?.restoreBook(id: id) }
        load()
    }

    /// Permanently deletes a soft-deleted book.
    public func purgeBook(id: String) {
        tryCatch(into: &errorMessage) { try api?.purgeBook(id: id) }
    }

    /// Restores a soft-deleted shelf.
    public func restoreShelf(id: String) {
        tryCatch(into: &errorMessage) { try api?.restoreShelf(id: id) }
        load()
    }

    /// Permanently deletes a soft-deleted shelf.
    public func purgeShelf(id: String) {
        tryCatch(into: &errorMessage) { try api?.purgeShelf(id: id) }
    }

    /// Empties the trash by purging every soft-deleted leaf, book
    /// and shelf in a single bulk FFI call. Returns the total number of
    /// items removed.
    @discardableResult
    public func emptyTrash() -> Int {
        let purged = tryCatch(into: &errorMessage) { try api?.emptyTrash() ?? 0 } ?? 0
        load()
        return Int(purged)
    }
}
