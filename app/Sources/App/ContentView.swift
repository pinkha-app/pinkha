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

// ── Root view: 4-tab layout ──────────────────────────────────────────────────

/// Root view — four tabs: Leafs, Books, Inbox, Search. The create
/// bubble lives in the TabView's bottom accessory so it docks alongside
/// the auto-positioned search bubble at the same vertical level as the
/// tab bar (iOS 26 multi-bubble layout, à la Photos / Music).
struct ContentView: View {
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
    @Environment(AppSettings.self) private var settings
    /// Live device color scheme (post AppSettings window override).
    /// Used as the fallback when no leaf is forcing a scheme via
    /// `readerMode.activeLeafColorScheme` — keeps the accessory bar
    /// matched to the global appearance instead of hard-coding light.
    @Environment(\.colorScheme) private var systemColorScheme

    /// Tracks crossing of the swipe-up haptic threshold so we fire
    /// the "ready to commit" tap exactly once per drag, not on every
    /// pixel past the line.
    @State private var swipeUpHapticFired = false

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
            .modifier(SidebarOnWideScreens(composer: composer, hasInboxNotification: store.hasInboxNotification))
            // A new library, a new tree: nothing pushed in one library (a
            // leaf, a shelf) survives into the other, whose ids differ.
            .id(store.connectionID)
            // iOS 26 tab-bar morphing : the tab bar collapses when the user
            // scrolls down so the content gets more breathing room, and
            // reappears on scroll-up.
            .tabBarMinimizeBehavior(.onScrollDown)
            // What actually detaches Search into its own bubble. iOS 27
            // reserves that "prominent" treatment — UITabBarController.h:
            // "…a UISearchTab that could become prominent (when
            // automaticallyActivatesSearch = true)". UISearchTab.h documents
            // that flag's default as NO, so the role alone is not enough.
            // This modifier is SwiftUI's spelling of setting it to YES.
            .tabViewSearchActivation(.searchTabSelection)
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
                guard phase == .background, let api = store.api else { return }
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
            // When a leaf is open with a Books-style theme override
            // (e.g. dark "Tranquille" while the app is in light mode),
            // mirror its effective `ColorScheme` onto the entire
            // TabView so the bottom-accessory bar (CreateBubble) and
            // the tab bar's own glass chrome render with matching
            // icon colors. Nil = no leaf is forcing a scheme right
            // now ; the tab bar follows the global appearance.
            .preferredColorScheme(readerMode.activeLeafColorScheme)
            // Inject the Composer so deep navigation destinations
            // (ShelfView, LeafView) can flip the creation context
            // when they appear / disappear without having to be passed
            // through every NavigationLink call site.
            .environment(composer)
            .environment(tabManager)
            .environment(recents)
            .environment(cardPictures)
            .onChange(of: store.loadGeneration, initial: true) { recents.reload(from: store.api) }
            .environment(store)
            .environment(publishing)
            // What the menu bar acts on (`PinkhaCommands`).
            .focusedSceneValue(\.composer, composer)
            .focusedSceneValue(\.offersClassicLibraryTools, !store.isVaultMode)
            // Reservations an interrupted publish left without content.
            .task { publishing.sweepAbandonedReservations() }
            .simultaneousGesture(swipeUpGesture)
            // Create bubble : single glass accessory hosting the four primary
            // entry points — new leaf, new book, new shelf and an
            // overflow menu (trash + imports). Stays visible across all tabs
            // so creation is always one tap away, à la Apple Music mini-player.
            // Fades with the tab bar in reader mode (`ReaderChromeFade`) and,
            // per PRO-60, is absent when the user is not at the library root. Toggleable in Settings →
            // Create bubble.
            //
            // **Use the official `isEnabled:` overload, NOT a custom helper.**
            // SwiftUI ships two overloads of `tabViewBottomAccessory` —
            // one without `isEnabled` and one with — both at the same type
            // signature. The `isEnabled` overload collapses the slot
            // properly without rebuilding the TabView subtree. A previous
            // custom `tabViewBottomAccessory(when:)` helper that swapped
            // between `self.tabViewBottomAccessory{...}` and bare `self`
            // landed in SwiftUI's `_ConditionalContent` which treats the
            // branch swap as a view replacement — that tore down the
            // inner NavigationStack mid-push and dropped the user back
            // on the home view after every tap.
            .tabViewBottomAccessory(isEnabled: shouldShowAccessory) {
                CreateBubble(
                    onNewLeaf: { composer.openNewLeaf() },
                    onNewBook: { composer.openNewBook() },
                    onNewShelf: { composer.openNewShelf() },
                    onShowTrash: { composer.showingTrash = true },
                    onShowBackup: { composer.showingBackup = true },
                    onShowDuplicates: { composer.showingDuplicates = true },
                    onDeleteAll: { composer.showingDeleteAllConfirm = true },
                    hasItemsForDeleteAll: !store.items.isEmpty,
                    onImportNotion: { composer.showingNotionImport = true },
                    onImportBear: { composer.showingBearImport = true },
                    onImportCraftTextBundle: { composer.showingCraftTextBundleImport = true },
                    onImportCraftCombined: { composer.showingCraftCombinedImport = true },
                    onShowAllLeaves: { openSwitcher() },
                    showsClassicLibraryTools: !store.isVaultMode
                )
                // `.tabViewBottomAccessory` hosts its content in a
                // UIKit-bridged container that doesn't pick up the
                // TabView's outer `.preferredColorScheme` (preference
                // values bubble UP the tree ; the hosting wrapper
                // doesn't republish them downward into the closure).
                //
                // The reliable fix per Apple's docs is to write
                // `\.colorScheme` directly into the environment of
                // the accessory subtree — that overrides SwiftUI's
                // `Color.primary` / `.secondary` resolution down here
                // without depending on preference propagation.
                .environment(\.colorScheme,
                             readerMode.activeLeafColorScheme
                                ?? systemColorScheme)
            }
            .modifier(ContentSheets(composer: composer, store: store, settings: settings, tabManager: tabManager))
            .modifier(ContentAlerts(composer: composer, store: store))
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

    /// Whether the CreateBubble should render in the current context.
    /// Returns false when the user has the "Hide outside Library root"
    /// setting on (default) AND is anywhere deeper than the library
    /// home (inside a shelf / leaf / book). Always true when the user
    /// has opted out.
    private var shouldShowAccessory: Bool {
        // The Mac has these buttons in its toolbar (`macCreationToolbar`).
        guard UIDevice.current.userInterfaceIdiom != .mac else { return false }
        // The group bar is there, and its `+`.
        guard composer.selectedTab != .recents else { return false }
        guard settings.hidesAccessoryOutsideLibraryRoot else { return true }
        return composer.currentContext == .root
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
                if newTab != composer.selectedTab { Haptic.tap() }
                composer.selectedTab = newTab
            }
        )) {
            Tab("Library", systemImage: "books.vertical.fill",
                value: Composer.TabKind.leaves) {
                LibraryView(store: store)
                    // Bumping `leavesHomeKey` from outside (the
                    // switcher's ✓ when all tabs are closed)
                    // force-recreates this view with fresh @State —
                    // the only reliable way to pop a NavigationStack
                    // whose path mutation didn't take (SwiftUI bug).
                    .id(composer.leavesHomeKey)
                    .modifier(TabBarHiddenOnMac())
            }
            Tab("Books", systemImage: "book.fill",
                value: Composer.TabKind.books) {
                BooksHomeView(store: store, openOnAppear: screenshotBookId)
                    .modifier(TabBarHiddenOnMac())
            }
            Tab("Recents", systemImage: "square.on.square", value: Composer.TabKind.recents) {
                RecentsView()
                    .modifier(TabBarHiddenOnMac())
            }
            Tab("Inbox",
                systemImage: store.hasInboxNotification ? "tray.badge.fill" : "tray.fill",
                value: Composer.TabKind.inbox) {
                InboxView(store: store)
                    .modifier(TabBarHiddenOnMac())
            }
            Tab(value: Composer.TabKind.search, role: .search) {
                SearchView(store: store)
                    .modifier(TabBarHiddenOnMac())
            }
        }
    }

    // ── Swipe-up to open switcher ────────────────────────────────────────

    /// Y-coordinate threshold (from the bottom of the screen) above
    /// which a swipe starts being eligible for the "open switcher"
    /// gesture. The tab bar + accessory sit in roughly the bottom
    /// 130 pt on a typical iPhone.
    private static let swipeUpStartBand: CGFloat = 140
    /// Upward translation past this distance (pt) commits the open.
    private static let swipeUpCommitDistance: CGFloat = 70
    /// Vertical-to-horizontal ratio that disqualifies a swipe as
    /// "mostly vertical". Smaller = stricter.
    private static let swipeUpDirectionRatio: CGFloat = 1.4

    /// Swipe-up from the tab bar opens the "All leaves" switcher
    /// (Safari pattern : the bottom toolbar zone is the canonical
    /// entry into the tab grid). `simultaneousGesture` lets it coexist
    /// with tab taps (no movement = tab tap fires; movement = our
    /// drag fires).
    private var swipeUpGesture: some Gesture {
        DragGesture(minimumDistance: 20, coordinateSpace: .global)
            .onChanged(swipeUpProgress)
            .onEnded(commitSwipeUpIfReady)
    }

    /// True if `value` is a candidate swipe-up : started near the
    /// bottom of the screen, moving up, and the motion is dominantly
    /// vertical. Doesn't require past-threshold — that's the commit.
    private func isCandidateSwipeUp(_ value: DragGesture.Value) -> Bool {
        // The cards are already what the switcher shows, and a finger near
        // the bottom there scrolls them or carries one.
        guard composer.selectedTab != .recents else { return false }
        // A mouse drag is no swipe; the Mac opens the switcher from its menu.
        guard UIDevice.current.userInterfaceIdiom != .mac else { return false }
        // `UIScreen.main` is deprecated since iOS 16 — read the active
        // window scene's screen instead. Falls back to 0 (gesture never
        // qualifies) if no scene is foreground, which is the safer
        // default than acting on a guessed height.
        let screenH = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .first(where: { $0.activationState == .foregroundActive })?
            .screen.bounds.height ?? 0
        let startedNearBottom = value.startLocation.y > screenH - Self.swipeUpStartBand
        let upward = value.translation.height < 0
        let mostlyVertical = abs(value.translation.height)
            > abs(value.translation.width) * Self.swipeUpDirectionRatio
        return startedNearBottom && upward && mostlyVertical
    }

    /// Tracks the in-flight drag — fires a single anticipation haptic
    /// when the user crosses the commit threshold so they feel "yes,
    /// release here will open the switcher" before they let go.
    private func swipeUpProgress(_ value: DragGesture.Value) {
        guard isCandidateSwipeUp(value) else {
            swipeUpHapticFired = false
            return
        }
        let crossed = value.translation.height < -Self.swipeUpCommitDistance
        if crossed && !swipeUpHapticFired {
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            swipeUpHapticFired = true
        }
    }

    /// On release, commit the open if the swipe was a candidate and
    /// crossed the threshold. Resets the haptic flag either way.
    private func commitSwipeUpIfReady(_ value: DragGesture.Value) {
        defer { swipeUpHapticFired = false }
        guard isCandidateSwipeUp(value) else { return }
        if value.translation.height < -Self.swipeUpCommitDistance {
            openSwitcher()
        }
    }

    /// Centralised "open the switcher" path. Card thumbnails come from
    /// `LeafSnapshotHook`'s `viewWillDisappear` capture, not from
    /// a live grab — re-opening a doc just shows its top, which is
    /// what the user prefers over a half-restored scroll mid-page.
    private func openSwitcher() {
        composer.showingAllLeaves = true
    }
}

// ── Wide screens ─────────────────────────────────────────────────────────────

/// The tab bar becomes a sidebar on an iPad and on the Mac, and folds back
/// into a tab bar when an iPad window narrows. The iPhone keeps its tab bar
/// exactly as it was: the style is not even applied there, so its detached
/// search bubble and bottom accessory cannot change.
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
    let hasInboxNotification: Bool

    func body(content: Content) -> some View {
        switch UIDevice.current.userInterfaceIdiom {
        case .phone:
            content
        case .mac:
            HStack(spacing: 0) {
                MacSidebar(composer: composer, hasInboxNotification: hasInboxNotification)
                Divider().ignoresSafeArea()
                content.tabViewStyle(.tabBarOnly)
            }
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

/// Bundles every modal presentation (create-doc sheet, trash, full-screen
/// switcher, import sheets) into one modifier. Extracted from `body` for the
/// same reason as `ContentAlerts` — without it the SwiftUI type checker hits
/// the "unable to type-check in reasonable time" wall when chained on top of
/// the alerts and the tab bar accessory.
private struct ContentSheets: ViewModifier {
    @Bindable var composer: Composer
    @Bindable var store: PinkhaStore
    @Bindable var settings: AppSettings
    @Bindable var tabManager: TabManager

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $composer.showingCreateLeaf) { createDocSheet }
            // From the Library's gear and from ⌘, in any section. The store
            // is injected explicitly, as for Backup below.
            .sheet(isPresented: $composer.showingSettings) {
                SettingsView(renderingSheet: AnyView(DefaultRenderingSheet().environment(store)))
                    .environment(store)
            }
            .sheet(isPresented: $composer.showingTrash) {
                TrashView().environment(store)
            }
            .sheet(isPresented: $composer.showingBackup) {
                // A vault has its own snapshots, restore and export
                // (PHASE-2-VAULT-APP § 6.3); Rust refuses the classic ones there.
                if store.isVaultMode {
                    VaultBackupView().environment(store)
                } else {
                    BackupView().environment(store)
                }
            }
            // Explicit `.environment(store)`, as for Backup: an iOS 26 sheet
            // doesn't reliably inherit the presenter's environment.
            .sheet(isPresented: $composer.showingDuplicates) {
                DuplicatesView().environment(store)
            }
            .fullScreenCover(isPresented: $composer.showingAllLeaves) {
                AllLeavesSwitcher(store: store) { leafId in
                    composer.showingAllLeaves = false
                    composer.pendingOpenLeaf = leafId
                }
                .environment(settings)
                .environment(tabManager)
                // The switcher's `+` bottom-bar action needs `composer`
                // to trigger the create-doc sheet. `fullScreenCover`
                // doesn't always propagate env objects to its content
                // root in iOS 26 — explicit injection is required.
                .environment(composer)
            }
            .sheet(isPresented: $composer.showingNotionImport) {
                NotionImportView(api: store.api) { store.load() }
            }
            .sheet(isPresented: $composer.showingBearImport) {
                BearImportView(api: store.api) { store.load() }
            }
            .sheet(isPresented: $composer.showingCraftTextBundleImport) {
                CraftTextBundleImportView(api: store.api) { store.load() }
            }
            .sheet(isPresented: $composer.showingCraftCombinedImport) {
                CraftCombinedImportView(api: store.api) { store.load() }
            }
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

// ── Alert stack ──────────────────────────────────────────────────────────────

/// Bundles the three top-level alerts (new shelf, delete-all step 1,
/// delete-all step 2) into a single modifier so the SwiftUI type-checker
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
            .alert("Delete all \(store.items.count) leaves?",
                   isPresented: $composer.showingDeleteAllConfirm) {
                Button("Delete All", role: .destructive) {
                    Task { @MainActor in
                        try? await Task.sleep(for: .milliseconds(300))
                        composer.showingDeleteAllConfirm2 = true
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This will remove all your leaves.")
            }
            .alert("Are you sure?", isPresented: $composer.showingDeleteAllConfirm2) {
                Button("Yes, delete everything", role: .destructive) {
                    store.deleteAll()
                    store.deleteAllBooks()
                    store.deleteAllShelves()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This cannot be undone.")
            }
    }
}

// ── Preview ───────────────────────────────────────────────────────────────────

#if DEBUG
/// Single root preview that mirrors `PinkhaApp.body` — wraps the
/// whole app so the Xcode Canvas can iterate on it without a full
/// build/install round-trip. Leaf that the iOS 26 `TabView` chrome
/// (tab bar + bottom accessory) and any layout that depends on it
/// still need a simulator/device to render properly; the Canvas is
/// best for in-view edits (typography, spacing inside content, etc.).
#Preview {
    ContentView()
        .environment(AppSettings())
        .tint(AppSettings().accentColor)
}
#endif
