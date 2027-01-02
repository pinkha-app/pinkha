import SwiftUI
import PinkhaDesignSystem
import PinkhaFFI
import PinkhaCore
import PinkhaComposer
import LeafFeature
import RecentsFeature
import SearchFeature
import BookFeature
import LibraryFeature
import ImportFeature

// ── Root view ──────────────────────────────────────────────────

/// Root view: Library, Recents, Books, Inbox and Search. Creating is each
/// screen's own `+` (`CreationMenu`); what acts on the library as a whole is
/// in Settings.
struct ContentView: View {
    @State private var barHandover = BarHandover()
    @State private var store = PinkhaStore()
    @State private var composer = Composer()
    @State private var tabManager = TabManager()
    /// The leaves kept open as cards; follows the library that is open.
    @State private var recents = RecentsModel()
    @State private var cardPictures = CardPictures()
    @State private var readerMode = ReaderMode()
    /// Publishing leaves to the web (PUBLISH-API): App Attest, Keychain.
    @State private var publishing = PublishCenter.live(diagrams: PageDiagrams())
    /// App-wide ambient-light monitor — drives `ReaderAppearance.ambient`
    /// ("Match Surroundings"). One instance for the whole app, injected
    /// via `@Environment` so any leaf can read its `isDark` derived
    /// value without spinning up its own brightness observer.
    @State private var ambientLight = AmbientLight()
    /// The one word said after an action. Each section shows it at its foot,
    /// and a sheet that acts keeps its own.
    @State private var messages = BriefMessages()
    @Environment(AppSettings.self) private var settings
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        ZStack {
            tabsChrome
            vaultOverlay
        }
        // Multi-finger long-press gesture installed at the window
        // level — sees every touch without participating in hit-testing.
        // Reader mode is a leaf-only affordance : entering it from the
        // library home or a book picker would just hide a tab bar with
        // nothing to read. We guard on `composer.currentContext` here
        // so the gesture is a no-op outside a leaf ; the same guard
        // applies to the toggle from LeafView's overflow menu (the
        // menu is simply absent on non-leaf surfaces).
        .multiFingerLongPress(
            enabled: settings.readerLongPressEnabled,
            fingerCount: settings.readerLongPressFingerCount
        ) {
            switch composer.currentContext {
            case .leaf:               readerMode.toggle()
            case .root, .shelf, .book:
                // Exit gesture still works even when not "in" a leaf
                // — if the user somehow ended up in reader mode and
                // navigated away, they can always come out.
                readerMode.exit()
            }
        }
        // Status bar hide is opt-in — most users want time/battery
        // visible while reading, but Lecteur-Safari fans can opt into
        // full immersion via the setting.
        .statusBarHidden(readerMode.isActive && settings.readerHidesStatusBar)
        .environment(readerMode)
        .environment(ambientLight)
        // Content dissolves under the bars on every tab and every pushed
        // screen. Outermost, so nothing presented from here sits above it.
        // Sheets do not inherit it: each scrolling sheet applies it at its
        // own root (measured in SoftScrollEdgesTests).
        .pinkhaSoftScrollEdges()
    }

    /// Wraps the existing tab-view + chrome stack. Extracted so the
    /// reader-mode overlay can live alongside it without having to
    /// thread all the modifiers through a second branch.
    @ViewBuilder
    private var tabsChrome: some View {
        rootTabs
            // iPad and Mac: a sidebar in place of the tab bar.
            .modifier(SidebarOnWideScreens(composer: composer, hidesFoldedSidebar: settings.hidesFoldedSidebar,
                                           hasInboxNotification: store.hasInboxNotification))
            // A new library, a new tree: nothing pushed in one library (a
            // leaf, a shelf) survives into the other, whose ids differ.
            .id(store.connectionID)
            // What actually detaches Search into its own bubble. iOS 27
            // reserves that "prominent" treatment — UITabBarController.h:
            // "…a UISearchTab that could become prominent (when
            // automaticallyActivatesSearch = true)". UISearchTab.h documents
            // that flag's default as NO, so the role alone is not enough.
            // This modifier is SwiftUI's spelling of setting it to YES.
            .tabViewSearchActivation(.searchTabSelection)
            // Does nothing, and must stay. Without it, a page left by a back
            // swipe stays in its stack's `path`: opened again it closes by
            // itself, and a card of Recents lands on the home. Measured on
            // iOS 27.3: a bottom accessory, or no Recents tab, changes
            // nothing; an empty drag is enough. The cause is not known.
            .simultaneousGesture(DragGesture(minimumDistance: 20, coordinateSpace: .global).onEnded { _ in })
            // Tab-bar hiding in reader mode is owned by `LeafView` (the
            // only context where reader mode is meaningful). Applying
            // it here AND there would double-toggle ; the leaf-level
            // modifier propagates up the NavigationStack / TabView
            // chain reliably.
            // Tint applied right on the TabView (BEFORE the .alert/.sheet
            // modifiers below) so only the selected-tab indicator picks up
            // the accent. Placing it later in the chain would have caused
            // the alerts/sheets attached afterwards to inherit the orange
            // env and repaint their default Buttons.
            .tint(settings.accentColor)
            // Lifts every screen off pure black in dark mode by
            // putting the window at UIKit's elevated interface
            // level — the same rung the app's own sheets already
            // sit on. Page and rows move together, so their
            // separation survives. Cf. ElevatedInterfaceLevel.
            .pinkhaElevatedSurfaces()
            // Sauvegarde automatique au passage en arrière-plan.
            //
            // Ce moment est le bon pour trois raisons : l'utilisateur ne
            // regarde plus l'écran, aucune frappe n'est en cours (donc la
            // base est cohérente), et iOS accorde encore un court sursis
            // d'exécution. `runIfDue` ne fait rien si l'intervalle n'est pas
            // écoulé, donc l'appel est bon marché à chaque bascule.
            //
            // Détaché du fil principal : l'écriture est bloquante et n'a
            // aucune raison de retarder la mise en veille de l'interface.
            // Préparer le conteneur iCloud dès le démarrage, hors du fil
            // principal. Le premier accès au conteneur est ce qui déclenche
            // sa mise à disposition par iOS ; attendre le premier instantané
            // pour le faire, c'est garantir que celui-là partira en local.
            .task {
                await Task.detached(priority: .utility) {
                    LibrarySnapshots.warmUpCloudContainer()
                }.value
            }
            // A `.pinkha` file someone sent (Messages, AirDrop, Files…):
            // imported as a fresh copy, then opened. On a cold launch the
            // file arrives before `connect()` has opened the library, and
            // before `LibraryView` listens for `pendingOpenLeaf` — whose
            // `onChange` never fires for a value set ahead of it. Hence
            // the wait.
            .onOpenURL { url in
                guard url.isFileURL, url.pathExtension.lowercased() == LeafSharing.fileExtension else { return }
                Task { @MainActor in
                    for _ in 0..<50 where store.api == nil {
                        try? await Task.sleep(for: .milliseconds(100))
                    }
                    guard let id = store.openSharedLeaf(at: url) else { return }
                    composer.selectedTab = .leaves
                    try? await Task.sleep(for: .milliseconds(400))
                    composer.pendingOpenLeaf = id
                }
            }
            .modifier(DeviceMirroring(store: store, settings: settings, tabManager: tabManager))
            // A vault's presenter leaves in the background and comes back,
            // with a full refresh, on return (PHASE-2-VAULT-APP § 3.4).
            .onChange(of: scenePhase) { _, phase in
                switch phase {
                case .active: store.vaultScenePhaseChanged(isActive: true)
                case .background: store.vaultScenePhaseChanged(isActive: false)
                default: break
                }
            }
            // Files changed elsewhere: their open editors reload (§ 3.5).
            .onChange(of: store.vaultChange) { _, change in
                guard let change else { return }
                tabManager.vaultFilesChanged(leafIds: change.leafIds)
            }
            .onChange(of: scenePhase) { _, phase in
                // An invented library must not enter the reader's own snapshots.
                guard phase == .background, !PinkhaStore.isEphemeralRun, let api = store.api else { return }
                // On a vault, the vault's own snapshots — and never the
                // classic ones: nothing changes in the classic library then,
                // and its rotation must not run (PHASE-2-VAULT-APP § 6.3).
                if store.isVaultMode {
                    guard let vault = store.openVault else { return }
                    Self.snapshotVaultInBackground(api: api, key: vault.key, root: vault.root)
                    return
                }
                Task.detached(priority: .utility) {
                    LibrarySnapshots.runIfDue(api: api)
                }
            }
            // A vault's launch census is known only once the vault has
            // opened, after the `.task` below has looked: it is watched here.
            .onChange(of: store.launchVerdict) { _, verdict in
                guard store.isVaultMode, case .libraryVanished(let previous) = verdict else { return }
                vanishedSince = previous
            }
            // A leaf whose theme forces a scheme (dark « Tranquille » in a
            // light app) takes the tab bar's glass with it. Nil: no leaf
            // forces one, and the bar follows the app.
            .preferredColorScheme(readerMode.activeLeafColorScheme)
            // Inject the Composer so deep navigation destinations
            // (ShelfView, LeafView) can flip the creation context
            // when they appear / disappear without having to be passed
            // through every NavigationLink call site.
            .environment(composer)
            .environment(messages)
            .environment(tabManager)
            .environment(recents)
            .environment(cardPictures)
            .modifier(RecentsUpkeep(
                recents: recents, composer: composer, store: store, settings: settings, tabManager: tabManager))
            .environment(store)
            .environment(publishing)
            // What the menu bar acts on (`PinkhaCommands`).
            .focusedSceneValue(\.composer, composer)
            .focusedSceneValue(\.showsRecentsTab, settings.showsRecentsTab)
            .focusedSceneValue(\.offersClassicLibraryTools, !store.isVaultMode)
            // Reservations an interrupted publish left without content.
            .task { publishing.sweepAbandonedReservations() }
            .modifier(ContentSheets(composer: composer, store: store, settings: settings, tabManager: tabManager))
            .modifier(ContentAlerts(composer: composer, store: store))
            .modifier(WhatsNewAtLaunch(composer: composer, store: store, settings: settings))
            .onAppear {
                tabManager.switchLibrary(scope: Self.tabScope(for: settings.libraryBackend))
                store.connect(backend: settings.libraryBackend)
            }
            // A leaf was renamed, from its page or from its row in a book:
            // the Library, the recents, Search and an open book all read the
            // name from the store.
            .onReceive(NotificationCenter.default.publisher(
                for: Composer.docTitleChangedNotification)) { _ in
                store.load()
            }
            // Settings › Advanced › Library in files: close one library,
            // open the other (PHASE-2-VAULT-APP § 6.1).
            .onChange(of: settings.libraryBackend) { _, backend in
                reconnect(to: backend)
            }
            .task { composer.bindQuickActions() }
            // Deterministic opening for UI tests and checks by hand, like
            // `--ui-test-settings`: reaching Backup otherwise means going
            // through a menu, unreliable on the simulator. A vault opens off
            // the main thread, so its Backup waits for it.
            .task {
                guard ProcessInfo.processInfo.arguments.contains("--ui-test-backup") else { return }
                for _ in 0..<50 where store.api == nil {
                    try? await Task.sleep(for: .milliseconds(100))
                }
                composer.showingBackup = true
            }
            .errorAlert(message: $store.errorMessage, onRetry: store.load)
            // Bibliothèque disparue depuis le lancement précédent (PRO-146) :
            // le dire, et proposer la restauration, plutôt que de laisser
            // l'utilisateur devant une bibliothèque vide sans explication.
            //
            // Par `.task` et non directement depuis le verdict : `connect()`
            // tourne dans `onAppear`, et présenter quelque chose depuis ce
            // tour-là rouvre la récursion de mise à jour documentée dans
            // CLAUDE.md. `.task` s'exécute sur un tour de boucle neuf.
            .task {
                if case .libraryVanished(let previous) = store.launchVerdict {
                    vanishedSince = previous
                }
                await openScreenshotScreen()
            }
            .alert(
                "Your library is empty",
                isPresented: Binding(get: { vanishedSince != nil }, set: { if !$0 { vanishedSince = nil } }),
                presenting: vanishedSince
            ) { _ in
                // In vault mode, Backup is the vault's own: « restore
                // missing leaves » from one of its snapshots.
                Button("Choose a snapshot") { composer.showingBackup = true }
                Button("Not now", role: .cancel) {}
            } message: { previous in
                Text("At its last launch on \(previous.date.formatted(date: .abbreviated, time: .shortened)), Pinkha held \(previous.liveLeaves) leaves and \(previous.liveBooks) books. Your snapshots can bring them back.")
            }
    }

    /// The screen an App Store screenshot shows, named by `--screen <name>`
    /// next to `--store-screenshots` (PRO-164). A launch argument rather
    /// than a URL: `simctl openurl` raises a system confirmation that ends
    /// up in the screenshot (lesson from ONT's `captures.sh`).
    ///
    /// Through `.task`, like the alert above: navigating from `onAppear`
    /// reopens the update recursion documented in CLAUDE.md.
    private func openScreenshotScreen() async {
        if ProcessInfo.processInfo.arguments.contains("--store-screenshots"),
           ProcessInfo.processInfo.arguments.contains("--mac-sidebar-folded") {
            composer.showsSidebar = false
        }
        switch screenshotScreen {
        case "leaf":
            // After the splash : `LibraryView` consumes `pendingOpenLeaf`
            // through `onChange`, which a value set before it exists never
            // fires.
            try? await Task.sleep(for: .seconds(1.5))
            composer.pendingOpenLeaf = store.demoLibrary?.showcaseLeafId
        case "book":
            composer.selectedTab = .books
        case "recents":
            composer.selectedTab = .recents
        default:
            break
        }
        #if DEBUG && targetEnvironment(macCatalyst)
        await MacWindowSnapshot.runSectionRoundTripIfRequested(composer: composer)
        #endif
    }

    /// The vault's automatic snapshot, if due, off the main thread.
    ///
    /// Unlike the classic one (a single `VACUUM INTO`), it reads every file
    /// of the vault through file coordination, so it asks iOS for the time
    /// to finish (`beginBackgroundTask`). If that time runs out, the
    /// suspension cancels the coordinated reads, and Rust abandons the
    /// snapshot without writing or rotating anything (§ 6.3): the next
    /// passage to the background tries again.
    private static func snapshotVaultInBackground(api: PinkhaApi, key: String, root: URL) {
        let assertion = BackgroundAssertion(name: "Vault snapshot")
        Task.detached(priority: .utility) {
            LibrarySnapshots.runVaultIfDue(api: api, key: key, vaultRoot: root)
            await assertion.end()
        }
    }

    /// The `--screen` value, under `--store-screenshots` only.
    private var screenshotScreen: String? {
        let args = ProcessInfo.processInfo.arguments
        guard args.contains("--store-screenshots"),
              let i = args.firstIndex(of: "--screen"), i + 1 < args.count
        else { return nil }
        return args[i + 1]
    }

    /// The demo book the Books tab opens for the `book` screenshot.
    private var screenshotBookId: String? {
        screenshotScreen == "book" ? store.demoLibrary?.showcaseBookId : nil
    }

    /// Relevé du lancement précédent quand la bibliothèque a disparu depuis.
    @State private var vanishedSince: LaunchRecord?

    // ── Vault mode ───────────────────────────────────────────────────────

    /// While a vault opens, and when it cannot: these cover the tabs, so
    /// that an unreachable vault never looks like an empty library (§ 2.3).
    @ViewBuilder
    private var vaultOverlay: some View {
        switch store.vaultStatus {
        case .opening:
            VaultOpeningView()
                .transition(.opacity)
        case .unreachable(let record, let failure):
            VaultAccessLostView(
                record: record,
                failure: failure,
                onChoose: { backend in settings.libraryBackend = backend },
                onRetry: { reconnect(to: settings.libraryBackend) },
                onClassic: { settings.libraryBackend = .classic })
            .transition(.opacity)
        case .classic, .open:
            EmptyView()
        }
    }

    /// Closes the current library and opens `backend`. The tabs and view
    /// models of one library never reach the other.
    private func reconnect(to backend: LibraryBackend) {
        store.disconnect()
        tabManager.switchLibrary(scope: Self.tabScope(for: backend))
        store.connect(backend: backend)
    }

    private static func tabScope(for backend: LibraryBackend) -> String? {
        backend.vaultKey.map { "vault.\($0)" }
    }

    // ── Root tabs ────────────────────────────────────────────────────────

    /// The five tabs. Extracted so the SwiftUI type-checker doesn't
    /// blow up on `body` once every `.sheet` / `.alert` modifier piles
    /// up — we hit the "unable to type-check this expression in
    /// reasonable time" wall when both were inlined.
    @ViewBuilder
    private var rootTabs: some View {
        TabView(selection: Binding(
            get: { composer.selectedTab },
            set: { newTab in
                if newTab != composer.selectedTab {
                    Haptic.tap()
                    barHandover.arrive()
                }
                composer.selectedTab = newTab
            }
        )) {
            Tab("Library", systemImage: "books.vertical.fill",
                value: Composer.TabKind.leaves) {
                LibraryView(store: store)
                    .briefMessages(in: .leaves, messages, composer)
                    .modifier(TabBarHiddenOnMac())
            }
            if settings.showsRecentsTab {
                Tab("Desk", systemImage: "square.on.square", value: Composer.TabKind.recents) {
                    RecentsView()
                        .modifier(TabBarHiddenOnMac())
                }
            }
            Tab("Books", systemImage: "book.fill",
                value: Composer.TabKind.books) {
                BooksHomeView(store: store, openOnAppear: screenshotBookId)
                    .briefMessages(in: .books, messages, composer)
                    .modifier(TabBarHiddenOnMac())
            }
            Tab("Inbox",
                systemImage: store.hasInboxNotification ? "tray.badge.fill" : "tray.fill",
                value: Composer.TabKind.inbox) {
                InboxView(store: store)
                    .briefMessages(in: .inbox, messages, composer)
                    .modifier(TabBarHiddenOnMac())
            }
            Tab(value: Composer.TabKind.search, role: .search) {
                SearchView(store: store)
                    .briefMessages(in: .search, messages, composer)
                    .modifier(TabBarHiddenOnMac())
            }
        }
        .task(id: composer.selectedTab) {
            // The Desk has no bar, and a launch may take a while to show one.
            for _ in 0..<10 {
                try? await Task.sleep(for: .milliseconds(600))
                if Task.isCancelled || barHandover.settle() { return }
            }
        }
    }

}

// ── Wide screens ─────────────────────────────────────────────────────────────

/// The tab bar becomes a sidebar on an iPad and on the Mac, and folds back
/// into a tab bar when an iPad window narrows. The iPhone keeps its tab bar
/// exactly as it was: the style is not even applied there, so its detached
/// search bubble cannot change.
///
/// The idiom never changes while the app runs, so the branch below is taken
/// once and never swapped — swapping it would rebuild the whole tab tree.
///
/// The Mac draws a sidebar of its own (#636): the system's keeps its labels
/// at 13 pt whatever their font, and `Font.pinkha` is the app's text size
/// there. The tab view stays underneath, its bar hidden: it is what keeps
/// each section as it was left.
private struct SidebarOnWideScreens: ViewModifier {
    let composer: Composer
    let hidesFoldedSidebar: Bool
    let hasInboxNotification: Bool

    func body(content: Content) -> some View {
        switch UIDevice.current.userInterfaceIdiom {
        case .phone:
            content
        case .mac:
            HStack(spacing: 0) {
                // Only where the full page is: another section keeps its sidebar.
                // Folded, it leaves a strip or nothing, as Settings say.
                if !(composer.pageFillsWindow && composer.selectedTab == .leaves) {
                    if composer.showsSidebar || !hidesFoldedSidebar {
                        MacSidebar(composer: composer, hasInboxNotification: hasInboxNotification)
                            .transition(.move(edge: .leading))
                        Divider().ignoresSafeArea()
                    } else {
                        // A column against the window's edge hands its bar to
                        // the window: its buttons fly to the far right.
                        Color.clear.frame(width: 1)
                    }
                }
                content.tabViewStyle(.tabBarOnly)
            }
            .animation(.snappy(duration: 0.25), value: composer.showsSidebar)
        default:
            content.tabViewStyle(.sidebarAdaptable)
        }
    }
}

/// On the Mac the sections are chosen from `MacSidebar`.
private struct TabBarHiddenOnMac: ViewModifier {
    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            content.toolbarVisibility(.hidden, for: .tabBar)
        } else {
            content
        }
    }
}

// ── Sheet stack ──────────────────────────────────────────────────────────────

/// Bundles every modal presentation (create-doc sheet, trash, import sheets) into one modifier. Extracted from `body` for the
/// same reason as `ContentAlerts` — without it the SwiftUI type checker hits
/// the "unable to type-check in reasonable time" wall when chained on top of
/// the alerts.
private struct ContentSheets: ViewModifier {
    @Bindable var composer: Composer
    @Bindable var store: PinkhaStore
    @Bindable var settings: AppSettings
    @Bindable var tabManager: TabManager

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $composer.showingCreateLeaf) { createDocSheet.environment(settings) }
            // From the Library's gear and from ⌘, in any section. What it
            // reads is injected explicitly, as for Backup below.
            .sheet(isPresented: $composer.showingSettings) {
                SettingsView(
                    renderingSheet: AnyView(DefaultRenderingSheet().environment(store)),
                    toolScreen: { AnyView(toolScreen($0)) })
                    .environment(store)
                    .environment(settings)
                    .pinkhaMacPageSheet()
            }
            // From the Mac's menus; Settings opens the same screens itself, a
            // sheet being unable to come up under another.
            .sheet(isPresented: $composer.showingTrash) { toolScreen(.trash) }
            .sheet(isPresented: $composer.showingBackup) { toolScreen(.backup) }
            .sheet(isPresented: $composer.showingDuplicates) { toolScreen(.duplicates) }
            .sheet(isPresented: $composer.showingNotionImport) { toolScreen(.notion) }
            .sheet(isPresented: $composer.showingBearImport) { toolScreen(.bear) }
            .sheet(isPresented: $composer.showingCraftTextBundleImport) { toolScreen(.craftTextBundle) }
            .sheet(isPresented: $composer.showingCraftCombinedImport) { toolScreen(.craftCombined) }
            // Belt-and-braces refresh : the import sheets each call
            // store.load() when the user taps Done, but they can also be
            // dismissed by a swipe-down or Cancel — paths where the
            // existing completion callback doesn't fire. We listen on each
            // `isPresented` falling edge to guarantee the home picks up
            // whatever the importer committed to SQLite before the dismiss.
            .onChange(of: composer.showingNotionImport) { _, isShowing in
                if !isShowing { store.load() }
            }
            .onChange(of: composer.showingBearImport) { _, isShowing in
                if !isShowing { store.load() }
            }
            .onChange(of: composer.showingCraftTextBundleImport) { _, isShowing in
                if !isShowing { store.load() }
            }
            .onChange(of: composer.showingCraftCombinedImport) { _, isShowing in
                if !isShowing { store.load() }
            }
    }

    /// Store and settings are injected explicitly: an iOS 26 sheet does not
    /// reliably inherit the environment of the view that presents it, and a
    /// view that reads a missing one stops the app (⌘, on the Mac did).
    private func toolScreen(_ tool: LibraryTool) -> some View {
        toolContent(tool).environment(settings)
    }

    @ViewBuilder
    private func toolContent(_ tool: LibraryTool) -> some View {
        switch tool {
        case .trash: TrashView().environment(store)
        case .backup:
            // A vault has its own snapshots, restore and export
            // (PHASE-2-VAULT-APP § 6.3); Rust refuses the classic ones there.
            if store.isVaultMode {
                VaultBackupView().environment(store)
            } else {
                BackupView().environment(store)
            }
        case .duplicates: DuplicatesView().environment(store)
        case .notion: NotionImportView(api: store.api) { store.load() }
        case .notionColors: NotionColorsView(api: store.api)
        case .bear: BearImportView(api: store.api) { store.load() }
        case .craftTextBundle: CraftTextBundleImportView(api: store.api) { store.load() }
        case .craftCombined: CraftCombinedImportView(api: store.api) { store.load() }
        }
    }

    /// The create-doc sheet body. The closures live inside the modifier so
    /// `composer` and `store` are captured without re-passing them.
    @ViewBuilder
    private var createDocSheet: some View {
        CreateLeafSheet(
            title: $composer.newTitle,
            prompt: composer.createMode == .leaf ? "Leaf title" : "Book title",
            navigationTitle: composer.createMode == .leaf ? "New Leaf" : "New Book",
            // Only the Leaf flow can attach to a book — the
            // Book creation flow doesn't make sense to nest
            // inside another DB.
            availableBooks: composer.createMode == .leaf ? store.books : [],
            api: composer.createMode == .leaf ? store.api : nil
        ) { bookId, propertyValues, standaloneStyle in
            handleCreateCommit(bookId: bookId,
                               propertyValues: propertyValues,
                               standaloneStyle: standaloneStyle)
        } onCancel: {
            composer.newTitle = ""
            composer.showingCreateLeaf = false
        }
    }

    private func handleCreateCommit(
        bookId: String?,
        propertyValues: [String: PropertyValueFfi],
        standaloneStyle: StandaloneStyle
    ) {
        switch composer.createMode {
        case .leaf:
            let newId: String?
            if let bookId = bookId {
                // User opted to file the leaf as a row of an
                // existing book — the store handles both the
                // doc creation AND the entry insert. We still
                // propagate the chosen style so the doc carries its
                // cover / icon / theme when opened from the DB.
                newId = store.createLeafInBook(
                    title: composer.newTitle,
                    bookId: bookId,
                    propertyValues: propertyValues,
                    style: standaloneStyle
                )
            } else {
                newId = store.createLeaf(title: composer.newTitle,
                                         in: composer.currentContext,
                                         style: standaloneStyle)
            }
            switch (composer.currentContext, newId) {
            case (.leaf(let parentId), let id?):
                // For `.leaf` context, the active editor's VM
                // owns the in-memory blocks. Signal it via the
                // composer so *it* performs the `addBlock` for the
                // Page reference — doing it from here behind the
                // VM's back would race with the next burst flush
                // and get overwritten.
                composer.pendingChildPage = Composer.PendingChildPage(
                    parentLeafId: parentId,
                    childLeafId: id
                )
            case (.book, _):
                // Inside a book : we just inserted a new row. Stay on
                // the BookView so the user sees the row land in the
                // table — opening the editor would queue a Library-
                // side push that only fires on tab switch (only
                // LibraryView consumes `pendingOpenLeaf`).
                break
            case (.root, let id?), (.shelf, let id?):
                // Open the doc right after the sheet dismisses so
                // the user lands in the editor (Apple Notes / Bear
                // pattern).
                composer.pendingOpenLeaf = id
            default:
                break
            }
        case .book:
            store.createBook(title: composer.newTitle, in: composer.currentContext)
        }
        composer.newTitle = ""
        composer.showingCreateLeaf = false
    }
}

// ── Recents ──────────────────────────────────────────────────────────────────

/// Keeps the cards true to the library and to the reader's settings: read
/// again with each load, closed when their time has come, and their leaves
/// locked as they go.
private struct RecentsUpkeep: ViewModifier {
    let recents: RecentsModel
    let composer: Composer
    let store: PinkhaStore
    let settings: AppSettings
    let tabManager: TabManager
    @Environment(\.scenePhase) private var scenePhase

    /// Short enough for a delay of a few seconds, which the wheel allows.
    private static let interval: Duration = .seconds(5)

    func body(content: Content) -> some View {
        content
            .onChange(of: store.loadGeneration, initial: true) {
                recents.reload(from: store.api)
                expire()
            }
            .onChange(of: settings.recentsClosing) { expire() }
            .task(id: ticks) {
                while ticks, !Task.isCancelled {
                    expire()
                    try? await Task.sleep(for: Self.interval)
                }
            }
            .onAppear { recents.onLeavesClosed = closeEditors }
            .onChange(of: settings.showsRecentsTab) { _, isShown in
                if !isShown, composer.selectedTab == .recents { composer.selectedTab = .leaves }
            }
    }

    private var ticks: Bool { scenePhase == .active && settings.recentsClosing.mode != .never }

    private var openLeaf: String? {
        if case .leaf(let id) = composer.currentContext { id } else { nil }
    }

    private func expire() {
        // A device that just came back would close cards from a stale Desk,
        // and that would win over the others'.
        if store.isVaultMode && !store.mirrorIsCurrent { return }
        guard let rule = settings.recentsClosing.rule() else { return }
        recents.expire(rule, reading: openLeaf)
    }

    /// A leaf stays open as long as it has a card, and « Lock a leaf when
    /// leaving it » waits until then.
    private func closeEditors(of closed: Set<String>) {
        let locking = settings.locksLeafOnLeaving && settings.showsRecentsTab
        Task { @MainActor in
            for leaf in closed where leaf != openLeaf {
                tabManager.cardClosed(leafId: leaf, locking: locking, api: store.api)
                await Task.yield()
            }
        }
    }
}

// ── Alert stack ──────────────────────────────────────────────────────────────

/// Bundles the top-level alerts (new shelf, delete all) into a single modifier so the SwiftUI type-checker
/// can chew through `body` — inlining the alerts on top of every `.sheet`
/// / `.fullScreenCover` already stacked there blew the "unable to
/// type-check in reasonable time" budget.
private struct ContentAlerts: ViewModifier {
    @Bindable var composer: Composer
    @Bindable var store: PinkhaStore

    func body(content: Content) -> some View {
        content
            .alert("New Shelf", isPresented: $composer.showingNewShelf) {
                TextField("Name", text: $composer.newShelfName)
                Button("Create") {
                    let trimmed = composer.newShelfName
                        .trimmingCharacters(in: .whitespaces)
                    guard !trimmed.isEmpty else { return }
                    store.createShelf(name: trimmed, in: composer.currentContext)
                    composer.newShelfName = ""
                }
                Button("Cancel", role: .cancel) { composer.newShelfName = "" }
            }
            .deleteAllConfirmation(isPresented: $composer.showingDeleteAllConfirm, store: store)
    }
}

// ── Preview ───────────────────────────────────────────────────────────────────

#if DEBUG
/// Single root preview that mirrors `PinkhaApp.body` — wraps the
/// whole app so the Xcode Canvas can iterate on it without a full
/// build/install round-trip. Leaf that the iOS 26 `TabView` chrome
/// (tab bar) and any layout that depends on it
/// still need a simulator/device to render properly; the Canvas is
/// best for in-view edits (typography, spacing inside content, etc.).
#Preview {
    ContentView()
        .environment(AppSettings())
        .tint(AppSettings().accentColor)
}
#endif

private extension View {
    /// The message host of one section: in front while the section is the
    /// selected one, above where its floating button would be.
    func briefMessages(in tab: Composer.TabKind, _ messages: BriefMessages, _ composer: Composer) -> some View {
        briefMessages(messages, isShowing: composer.selectedTab == tab, lift: floatingActionClearance)
    }
}
