import SwiftUI
import PinkhaFFI
import PinkhaRichText
import PinkhaCore
import PinkhaComposer
import PinkhaDesignSystem

// ── Leaf view ─────────────────────────────────────────────────────────────

/// Full-screen leaf editor: cover + icon, title, block list, undo/redo pill.
public struct LeafView: View {
    /// `@Bindable` (not `@State`) because the VM is owned by `TabManager`
    /// — LeafView is recreated on every push but the VM lives for as
    /// long as the tab is open, keeping its blocks/undo/burst state alive
    /// across navigations à la Safari.
    @Bindable var vm: LeafViewModel
    /// Injected by `ContentView` so we can flip the global creation
    /// context to this leaf while it's on screen — `New …` from
    /// the bubble then creates child leaves or embedded books inside
    /// this doc, à la Notion.
    @Environment(Composer.self) var composer
    @Environment(TabManager.self) var tabManager
    /// Lets the overflow menu surface a "Reader mode" entry — the
    /// CreateBubble's ⋯ entry is unreachable when the user is inside
    /// a leaf with PRO-60's auto-hide enabled (the bubble is hidden),
    /// so a parallel entry in the leaf's own toolbar is required.
    @Environment(ReaderMode.self) var readerMode
    @Environment(AmbientLight.self) var ambientLight
    /// Read-only here — drives the optional spotlight tint applied in
    /// `blockListRow`. The setting is owned at the app level so every
    /// leaf picks the same look without having to re-fetch it.
    @Environment(AppSettings.self) var settings
    /// Used by the breadcrumb in the toolbar to walk up the
    /// parent-doc chain (`parentLeafId` is on the metadata, not on
    /// the active VM).
    @Environment(PinkhaStore.self) var store
    /// Pops the editor when the title-bubble menu confirms a delete.
    @Environment(\.dismiss) var dismiss
    /// Drives the flush-on-background below.
    @Environment(\.scenePhase) var scenePhase
    @Environment(\.accessibilityReduceMotion) var reduceMotion
    @Environment(\.readingSession) var readingSession
    @Environment(\.dynamicTypeSize) var textSize
    @State var readingPause = ReadingPause()
    @State var showingBlockPicker = false
    @State var insertion = BlockInsertion()
    @State var editMode: EditMode = .inactive
    @State var focusTitle = false
    @State var titleFocusOffset: Int? = nil
    @State var titleInNavBar = false
    @State var barGatherer = BarGatherer()
    /// What the bar's buttons leave of it is the title's.
    @State var pageWidth: CGFloat?
    @State var documentIcon: String?
    @State var recentEmojis: [String]
    @State var selectedBlocks: Set<String> = []
    /// Selected blocks the last action could not apply to.
    @State var skippedBlockCount = 0
    /// How many the last action copied: nothing else on screen shows it.
    @State var copiedBlockCount = 0
    /// The block held by the finger, and all those that move with it.
    @State var draggedBlock: String?
    @State var carriedBlocks: Set<String> = []
    @State var keyboardVisible = false
    /// Set when the user taps a `pinkha://leaf/{uuid}` link inside the
    /// editor. The `navigationDestination` below pushes a new
    /// `LeafView` whenever this becomes non-nil — the mention link
    /// resolves to an internal navigation rather than an external URL open.
    @State var pushedLeaf: PushedLeaf? = nil
    /// `true` while the toolbar's overflow `…` Menu popover is on
    /// screen. iOS 26 dims the popover whenever a `.glassEffect()`
    /// overlay is visible underneath it (UndoRedoPill in our
    /// layout). Driven by an invisible `Color.clear` placed at the
    /// top of the Menu's content — its `onAppear` / `onDisappear`
    /// fire on present / dismiss. While `true`, `overlayButtons`
    /// hides the UndoRedoPill so the popover renders bright.
    @State var isOverflowMenuOpen: Bool = false
    /// Bible-Strong-style spotlight: when the doc is opened from a search
    /// hit, the matched block stays sharp while the rest of the page is
    /// blurred + dimmed. Cleared on the first user interaction (tap or
    /// scroll) so editing resumes naturally.
    @State var spotlightBlockId: String? = nil
    /// A block to bring on screen, asked from inside the leaf (a footnote and
    /// its mark). Counted, so that asking twice for the same one works.
    @State var requestedBlock: BlockRequest? = nil
    @State var openedTag: OpenedTag? = nil
    @State var editedFormula: FormulaEdit? = nil
    /// Locks the auto-spotlight to the very first scroll movement we
    /// initiated — without this, the programmatic `proxy.scrollTo` below
    /// would itself trigger the "user scrolled, drop the spotlight" path.
    @State var spotlightArmedAt: Date? = nil
    /// Cache of `id → metadata` for every non-deleted doc, used to
    /// walk the `parentLeafId` chain for the breadcrumb. Loaded once
    /// on appear from `vm.api.listLeaves()` (which includes
    /// sub-pages, unlike `store.leaves` which is root-only).
    @State var docMetaById: [String: LeafMetaFfi] = [:]
    /// Presents the graphical date picker that lets the user
    /// override (or reset) the leaf's publish date — separate
    /// from the immutable creation timestamp. Triggered from the
    /// overflow menu in the toolbar.
    @State var showingPublishDateSheet = false
    @State var isConfirmingDeletion = false
    @State var showingProperties = false
    /// Presents the "Add to a book" sheet — picks a target DB
    /// and edits its row's property values for this leaf.
    /// Triggered from the overflow menu in the toolbar.
    @State var showingAttachToBookSheet = false
    /// Publishing to the web. Optional: previews and tests that build a
    /// `LeafView` without it simply get no Publish entry.
    @Environment(RecentsModel.self) var recents: RecentsModel?
    @Environment(PublishCenter.self) var publishing: PublishCenter?
    @Environment(BriefMessages.self) var messages: BriefMessages?
    @State var showingPublishSheet = false
    /// PRO-62 : "Themes & settings" sheet (text size + theme grid +
    /// brightness + customize theme sub-sheet). Triggered from the
    /// overflow menu's "Themes & settings" row.
    @State var showingReaderSettingsSheet = false
    /// Local per-leaf typography state — temporary in-memory storage
    /// until the corresponding Rust `Leaf` fields ship. Lifted here
    /// so the sheet can bind to it directly via `$readerFontScale`
    /// etc., and the values persist across re-opens of the sheet
    /// within the same leaf session.
    /// Local mirror of the system brightness so SwiftUI's Slider has a
    /// reactive source to bind to (UIScreen.main.brightness isn't
    /// `@Observable` ; binding the slider directly to it left the
    /// thumb stuck because get() returned a non-observed value).
    /// `onChange(of:)` writes the value back to `UIScreen.brightness`
    /// in real time as the user drags.
    @State var readerBrightness: Double = Double(UIScreen.main.brightness)
    /// Snapshot of the system screen brightness captured the moment
    /// the reader-settings sheet appears. Restored on dismiss so a
    /// notes app doesn't permanently dim the user's device (Apple
    /// Books does NOT restore — we diverge here intentionally).
    @State var originalScreenBrightness: CGFloat? = nil
    /// PRO-62 : presents the "Personnaliser le thème" sub-sheet on
    /// top of the main reader settings sheet.
    @State var showingCustomizeThemeSheet = false

    // PRO-62 — typography state is now persisted on the leaf via
    // `vm.readerSettings`. The sheet binds directly to that bundle ;
    // no more SwiftUI-local mirrors that get lost on dismiss.
    /// Legacy UserDefaults key for the lock state, retained for the one-shot
    /// migration in `onAppear` — the canonical store is now `vm.locked`.
    let lockKey: String
    let iconKey: String

    var onDisappear: (() -> Void)? = nil
    /// Optional block UUID to scroll to once the leaf finishes
    /// loading. Set by callers like the search view so a hit jumps
    /// straight to the matched block instead of the top of the doc.
    let scrollToBlockId: String?
    /// Set by `LeafPager`: whether this page is only being glimpsed.
    let glimpse: PageGlimpse?

    /// Build a LeafView around an existing VM (the typical path —
    /// callers fetch the VM from `TabManager.open(leafId:)` so the
    /// tab keeps its in-memory state).
    public init(vm: LeafViewModel,
         onDisappear: (() -> Void)? = nil,
         scrollToBlockId: String? = nil,
         glimpse: PageGlimpse? = nil) {
        let leafId = vm.leafId
        let lockKey = Self.lockKeyFor(leafId: leafId)
        let iconKey = Self.iconKeyFor(leafId: leafId)
        self.vm = vm
        _documentIcon = State(initialValue: UserDefaults.standard.string(forKey: iconKey))
        _recentEmojis = State(initialValue: loadRecentEmojis())
        self.lockKey = lockKey
        self.iconKey = iconKey
        self.onDisappear = onDisappear
        self.scrollToBlockId = scrollToBlockId
        self.glimpse = glimpse
    }

    public var body: some View {
        // ScrollViewReader gives us `proxy.scrollTo(id:)` for search
        // hits, but it doubles as a SwiftUI preference container —
        // when a `.toolbar` modifier and per-row `.background` /
        // `.blur` / `.animation` modifiers all live inside its closure,
        // mutating any @State during a `withAnimation` triggers an
        // infinite preference-update loop in AttributeGraph (logged in
        // Sentry as a recursive `DynamicPreferenceCombiner` chain →
        // stack overflow).
        //
        // Mitigations:
        //   1. State mutations land on a fresh runloop turn via
        //      `.task(id:)` instead of `onAppear + asyncAfter`, so
        //      `spotlightBlockId` is never written during the same
        //      layout pass that materialises the rows.
        //   2. The global `.simultaneousGesture(TapGesture)` was
        //      removed — the scroll-driven `dismissSpotlight()` in
        //      `documentList.onScrollGeometryChange` is enough to cover
        //      "user takes back control."
        // Fond du thème, en CALQUE SÉPARÉ à la racine.
        //
        // Il vivait avant en `.background(...)` sur la liste, donc soumis à
        // la zone sûre : le papier s'arrêtait net sous la barre d'état et
        // au-dessus de la barre d'onglets, et la bande libérée par le
        // clavier restait au gris système.
        //
        // Le corriger là-bas revenait à élargir l'exclusion de zone sûre de
        // la liste — or c'est cette même zone qui définit la fenêtre visible
        // dont dépend l'ancre de `proxy.scrollTo`. Un `.ignoresSafeArea()`
        // nu y faisait viser 90 % d'un écran s'étendant sous le clavier :
        // le bloc atterrissait derrière lui et le défilement au tap
        // paraissait mort.
        //
        // En frère du ScrollViewReader dans un ZStack, le fond couvre tout
        // l'écran sans participer à la mise en page de la liste. Les deux
        // besoins cessent de se disputer le même point.
        ZStack {
            leafPaper.ignoresSafeArea()

            ScrollViewReader { proxy in
                ZStack(alignment: .bottomTrailing) {
                    // Pas de défilement automatique quand un bloc prend le
                    // focus. UIKit révèle déjà le curseur tout seul quand la
                    // vue de texte devient premier répondant — c'est le
                    // comportement natif de n'importe quel champ de saisie, et
                    // il suffit.
                    //
                    // La version maison visait 90 % de la fenêtre visible,
                    // 420 ms après chaque changement de bloc. Or cette fenêtre
                    // est définie par la zone sûre du bas, celle-là même que le
                    // clavier et le fond du thème font bouger : les trois se
                    // disputaient un seul point, et réparer l'un déréglait les
                    // autres. Retiré sur demande après l'avoir constaté.
                    //
                    // `vm.activeBlockId` reste utile ailleurs (le sélecteur de
                    // blocs insère après le bloc actif) — seul l'effet de
                    // défilement disparaît.
                    documentList
                        .task(id: scrollToBlockId) {
                            guard let target = scrollToBlockId else { return }
                            try? await Task.sleep(for: .milliseconds(350))
                            await bringOnScreen(target, with: proxy)
                        }
                        .task(id: requestedBlock) {
                            guard let target = requestedBlock?.id else { return }
                            await bringOnScreen(target, with: proxy)
                        }
                    overlayButtons
                }
            }

            SteadyScrollEdges(
                controlsShare: readerMode.isActive ? 0 : 1,
                topBarShare: barGatherer.blurShare
            ).ignoresSafeArea()

            gatheringControls
        }
        .modifier(KeyboardRegionGate(keyboardVisible: keyboardVisible))
        .modifier(FullTextWhenLockedModifier(vm: vm, glimpse: glimpse))
        .modifier(LockWhileReadingModifier(
            vm: vm, glimpse: glimpse, isBusy: isSelecting || isOverflowMenuOpen || keyboardVisible))
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pageWidth = $0 }
        .environment(\.leafPaper, leafPaper)
        .sheet(item: $editedFormula) { FormulaSheet(edit: $0) }
        .sheet(item: $openedTag) { tag in
            TagLeavesSheet(tag: tag.name, api: vm.api) { leafId in
                openedTag = nil
                if leafId != vm.leafId { pushedLeaf = PushedLeaf(id: leafId) }
            }
        }
        // Read by `LeafPager` to paint around the page it turns.
        .preference(key: LeafPageSurfaceKey.self, value: pageSurface)
    }

    /// Scrolls to a block and lights it up.
    private func bringOnScreen(_ target: String, with proxy: ScrollViewProxy) async {
        withAnimation(.easeOut(duration: 0.25)) { proxy.scrollTo(target, anchor: .center) }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled else { return }
        withAnimation(.easeInOut(duration: 0.35)) {
            spotlightBlockId = target
            spotlightArmedAt = Date()
        }
    }

    /// `nil` when a mark has no note, or a note no mark: felt, not silent.
    func showBlock(_ block: EditableBlock?) {
        guard let block else {
            Haptic.warning()
            return
        }
        requestedBlock = BlockRequest(id: block.id, count: (requestedBlock?.count ?? 0) + 1)
    }

    /// Restores the system brightness when the reader sheet closes, so a
    /// notes app does not leave the screen dimmed. Same scene-based write as
    /// `applyScreenBrightness`.
    func restoreScreenBrightness() {
        guard let original = originalScreenBrightness else { return }
        applyScreenBrightness(Double(original))
        originalScreenBrightness = nil
    }

    /// The reader settings sheet (« Aa »), with the Customize Theme sheet
    /// stacked on it. Its own property: inline, `body` grew past what the
    /// type checker accepts.
    var readerSettingsSheet: some View {
        ReaderSettingsSheet(
            theme: Binding(
                get: { vm.theme },
                // A tile hands its key: `nil` is Original's.
                set: { selectReaderTheme($0.flatMap(AppSettings.Theme.init(rawValue:)) ?? .original) }
            ),
            selectedTheme: effectiveTheme,
            fontScale: Binding(
                get: { vm.readerSettings.fontScale },
                set: { newValue in
                    var s = vm.readerSettings
                    s.fontScale = newValue
                    vm.saveReaderSettings(s)
                }
            ),
            // Slider binds to the @State mirror so SwiftUI gets a
            // reactive value to drive the thumb ; the .onChange
            // below pushes every update to UIScreen.brightness
            // in real time.
            brightness: $readerBrightness,
            appearance: Binding(
                get: { ReaderAppearance.parse(vm.readerSettings.themeAppearance) },
                set: { newMode in
                    var s = vm.readerSettings
                    s.themeAppearance = newMode.rawValue
                    // Mirror the resolved bool onto the legacy
                    // field so an older app version reading this
                    // row still sees a sensible value (and so any
                    // call site we haven't migrated yet keeps
                    // returning the right answer).
                    s.themeDarkVariant = newMode.effectiveDark(
                        systemIsDark: deviceIsDark,
                        settingsIsDark: appWideIsDark,
                        ambientIsDark: ambientIsDark
                    )
                    vm.saveReaderSettings(s)
                }
            ),
            systemIsDark: deviceIsDark,
            settingsIsDark: appWideIsDark,
            ambientIsDark: ambientIsDark,
            themeOptions: ReaderThemeOption.all,
            onPersonnaliser: {
                showingCustomizeThemeSheet = true
            },
            onUseDefaultRendering: vm.hasOwnReaderSettings
                ? { vm.useDefaultReaderSettings() }
                : nil,
            onClose: { showingReaderSettingsSheet = false }
        )
        // Apple Books pins the reader settings sheet at ~62 % of
        // screen height (re-measured pixel-by-pixel 2026-06-26).
        // Drag indicator IS visible in Apple Books — the X close
        // button is the affordance for tap-to-dismiss, the grabber
        // is the affordance for swipe-to-dismiss (we used to hide
        // it ; that diverged from Books).
        .presentationDetents([.fraction(0.62)])
        .presentationDragIndicator(.visible)
        // Force the sheet to inherit the leaf's resolved color
        // scheme. Sheets are presented in their own UIKit hosting
        // window, which doesn't pick up the presenter's
        // `.preferredColorScheme(...)` modifier — without this
        // the sheet renders in the GLOBAL app appearance even
        // when the leaf is in a dark Books theme.
        .preferredColorScheme(
            effectiveTheme.effectiveColorScheme(
                darkVariant: effectiveThemeDarkVariant
            )
        )
        // Liquid Glass : iOS 26 sheets ride on a translucent
        // material by default ONLY when their content background
        // is non-opaque. The sheet's inner VStacks now use
        // translucent fills, so the thin material requested here
        // shows through. `.thinMaterial` matches the Apple Books
        // reader settings sheet density.
        .presentationBackground(.thinMaterial)
        .onAppear {
            // Snapshot the current brightness for restore-on-dismiss.
            originalScreenBrightness = UIScreen.main.brightness
            // Sync the @State mirror with the actual system value
            // (in case it changed since the leaf opened).
            readerBrightness = Double(UIScreen.main.brightness)
            // No more dark-variant auto-seed here : the new
            // appearance enum defaults to `.settings`, which
            // already pulls from the app-wide toggle. Forcing
            // `dark` when the system is dark would silently
            // upgrade legacy `.settings` leaves into per-leaf
            // overrides and prevent them from following the
            // global preference afterwards.
        }
        .onChange(of: readerBrightness) { _, newValue in applyScreenBrightness(newValue) }
        .sheet(isPresented: $showingCustomizeThemeSheet) { customizeThemeSheet }
    }

    /// Pushes the reader sheet's brightness slider onto the screen.
    ///
    /// `UIScreen.main` is soft-deprecated on iOS 16+ and on some scene
    /// configurations the legacy setter is silently ignored (the read still
    /// works but the write is a no-op). Walk through the active
    /// `UIWindowScene` instead — this is the modern path and is the only one
    /// that reliably mutates brightness on iOS 26.
    ///
    /// SIMULATOR CAVEAT : the simulator has no backlight, so brightness
    /// writes appear to no-op even with this path. The slider works on a
    /// real device.
    func applyScreenBrightness(_ value: Double) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let active = scenes.first { $0.activationState == .foregroundActive }
        (active ?? scenes.first)?.screen.brightness = CGFloat(value)
    }

    /// PRO-62 step 9 : customize-theme sub-sheet stacked on top of the main
    /// settings sheet. Bindings flow through `vm.readerSettings` so changes
    /// persist on the leaf. Its own property: inline, the expression was
    /// too large for the type checker.
    var customizeThemeSheet: some View {
        ReaderThemeCustomizationSheet(
            scope: .leaf,
            // The leaf's opening blocks, rendered by the same rows.
            previewContent: .leaf(blocks: vm.blocks, locked: vm.locked,
                                  callbacks: { blockCallbacks(for: $0) }),
            fontFamily: Binding(
                get: { vm.readerSettings.fontFamily ?? "System" },
                set: { newValue in
                    var s = vm.readerSettings
                    s.fontFamily = newValue == "System" ? nil : newValue
                    vm.saveReaderSettings(s)
                }
            ),
            bold:               readerSettingsBinding(\.bold),
            lineSpacing:        readerSettingsBinding(\.lineSpacing),
            paragraphSpacing:   readerSettingsBinding(\.paragraphSpacing),
            letterSpacing:      readerSettingsBinding(\.letterSpacing),
            wordSpacing:        readerSettingsBinding(\.wordSpacing),
            marginScale:        readerSettingsBinding(\.marginScale),
            justify:            readerSettingsBinding(\.justify),
            customLayoutEnabled: readerSettingsBinding(\.customLayoutEnabled),
            // Apple Books pattern : the Reset action is
            // disabled when the user hasn't deviated from the
            // theme's factory defaults. We compare every
            // typography field to the theme baseline ; the
            // font_scale + font_family overrides also flag
            // the leaf as dirty since they survive theme
            // changes.
            canReset: !isAtThemeFactoryDefaults,
            // Theme palette mirroring the live leaf — preview
            // surface uses the same bg / fg the user will
            // actually see once they commit.
            previewBackground: leafPaper,
            previewForeground: settings.ink(of: effectiveTheme, darkVariant: effectiveThemeDarkVariant
            ) ?? Color(uiColor: .label),
            // Falls back the preview's font to the active
            // theme's family when the user hasn't picked a
            // custom one (picker shows "System").
            themeFontFamily: effectiveTheme.fontFamily,
            themeFontDisplayName: effectiveTheme.fontDisplayName,
            // The same value the A− / A+ of the sheet beneath
            // writes: the two controls cannot disagree.
            fontScale: readerSettingsBinding(\.fontScale),
            readerTheme: effectiveTheme,
            themeIsDarkVariant: effectiveThemeDarkVariant,
            themeOptions: ReaderThemeOption.all,
            onSelectTheme: { selectReaderTheme($0) },
            applyToAllLeafCount: store.allLeaves.count,
            onApplyToAll: { applyRenderingToAllLeaves() },
            onCommit: { showingCustomizeThemeSheet = false },
            onDiscard: { showingCustomizeThemeSheet = false },
            onReset: {
                // Apple Books pattern : Reset reverts the
                // leaf to the ACTIVE THEME's factory defaults,
                // not to generic LeafReaderSettings defaults,
                // and keeps the leaf's light / dark choice.
                vm.saveReaderSettings(RenderingDefaults.factorySettings(
                    of: effectiveTheme, keepingAppearanceOf: vm.readerSettings))
            }
        )
        // The preview's block rows read these (a Todo reads
        // AppSettings, a verse the store); a sheet does not reliably
        // inherit them on iOS 26 (cf. BackupView).
        .environment(settings)
        .environment(store)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
    }

    /// The page's paper: the theme's colour, or Pinkha's own surface for
    /// Original. The Customize Theme preview is painted with it too; it used
    /// `systemBackground`, which is not that surface.
    var leafPaper: Color {
        settings.paper(of: effectiveTheme, darkVariant: effectiveThemeDarkVariant)
            ?? Color.pinkhaSurface(dark: effectiveThemeDarkVariant)
    }

    // ── Main list ────────────────────────────────────────────────────────────

    /// The blocks, laid out by the same pieces as the Customize Theme
    /// preview (`LeafBlockRow`, `LeafBlockRowChrome`).
    ///
    /// iOS 27's `.reorderable()` / `.reorderContainer(for:)` pair replaces
    /// the classic `.onMove` handler with a diff-based API. Under iOS 26 we
    /// keep the working `.onMove` path.
    ///
    /// La chrome de rangée (`LeafBlockRowChrome` : fond, séparateur, ET
    /// marges) se pose sur le `ForEach`, jamais dans la rangée. Sur iOS 27,
    /// `.reorderable()` ne laisse survivre aucun modificateur `listRow*` posé
    /// à l'intérieur : un trait réapparaissait entre chaque bloc, puis le
    /// fond système recouvrait le papier du thème (#423B30 en haut, #1C1C1E
    /// en dessous). Les marges y passaient aussi, sans que personne le voie :
    /// la rangée retombait sur les marges par défaut de la liste — un écart
    /// vertical de plus entre chaque bloc, et un curseur MARGINS sans effet
    /// (mesuré par `ReaderOptionsGeometryTests` et l'épreuve de parité).
    @ViewBuilder
    var blockRows: some View {
        let hidden = vm.blocks.rowsHidden(by: vm.foldedCallouts)
        let chrome = LeafBlockRowChrome(margin: ReaderTypographyOverrides(vm.readerSettings).pageMargin)
        if #available(iOS 27.0, *) {
            ForEach($vm.blocks) { $block in blockListRow($block, hidden: hidden) }
                .reorderable()
                .modifier(chrome)
        } else {
            ForEach($vm.blocks) { $block in blockListRow($block, hidden: hidden) }
                .onMove(perform: moveOnIOS26)
                .modifier(chrome)
        }
    }

    /// A locked leaf does not move.
    private var moveOnIOS26: ((IndexSet, Int) -> Void)? {
        guard !vm.locked else { return nil }
        return { vm.moveBlock(from: $0, to: $1) }
    }

    /// The list itself, built like the preview's (`LeafBlockListStyle`).
    var blockList: some View {
        List { documentRows }
            .modifier(LeafBlockListStyle())
            .modifier(ReadableColumn())
            .modifier(BlockReorderContainerModifier(
                isEnabled: !vm.locked, onLift: lift, onDrop: drop, onEnd: endDrag))
    }

    /// Everything the leaf's list holds, top to bottom. Its own property so
    /// the list's long modifier chain type-checks in reasonable time.
    @ViewBuilder
    var documentRows: some View {
        // LeafDecorView always renders — even in reader mode. The
        // cover and the icon are part of the doc's identity, and
        // the "Add cover / Add icon" placeholders (when neither is
        // set) are part of the leaf layout, not interactive nav
        // chrome. Reader mode strips toolbar, tab bar, undo/redo,
        // AddBlockButton — the document content stays.
        LeafDecorView(
            cover: vm.cover, icone: vm.icon, recentEmojis: recentEmojis,
            verrouille: vm.locked,
            onCouverture: { vm.saveCover($0) },
            onImageData: { data in Task { await vm.saveCoverImage(data: data) } },
            onImageFichier: { url in Task { await vm.saveCoverImageFromFile(url) } },
            onIcone: { nouvelleIcone in
                // The icon is now persisted in the Rust leaf via the
                // FFI — same model as the cover. The legacy UserDefaults
                // fallback is kept for newly-typed emojis (we still track
                // the "recently used" list in UserDefaults) but the
                // canonical store is SQLite.
                vm.saveIcon(nouvelleIcone)
                if let nouvelleIcone {
                    recentEmojis = saveRecentEmoji(nouvelleIcone)
                }
            }
        )
        .listRowBackground(Color.clear).listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets()).moveDisabled(true).deleteDisabled(true)

        LeafTitleView(title: $vm.title, focusDemande: $focusTitle,
                          focusCursorOffset: $titleFocusOffset,
                          onSave: vm.saveTitle,
                          onNewBlock: { tail in
                              let spans = tail.isEmpty ? [] : [InlineTextFfi(content: tail, styles: [])]
                              vm.addBlock(type: .text, initialSpans: spans, atStart: true)
                          },
                          themeForeground: settings.ink(of: effectiveTheme, darkVariant: effectiveThemeDarkVariant).map(UIColor.init),
                          keyboardAppearance: effectiveKeyboardAppearance)
            .disabled(vm.locked)
            .listRowBackground(Color.clear).listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 16, leading: 20, bottom: 8, trailing: 20))
            .moveDisabled(true).deleteDisabled(true)

        if let properties = vm.properties, !properties.showsNothing {
            LeafPropertyRows(
                properties: properties,
                ink: settings.ink(of: effectiveTheme, darkVariant: effectiveThemeDarkVariant),
                onOpen: { showingProperties = true },
                onOpenPublishDate: { if vm.locked { showingProperties = true } else { showingPublishDateSheet = true } })
                .modifier(LeafPropertyRowsChrome())
        }

        // DIAGNOSTIC PRO-61 bisect step 2 : re-enable the two
        // NON-glass list rows (EmptyEditorState + AddBlockButton)
        // while keeping the UndoRedoPill glass overlay
        // disabled (in LeafView+Toolbar.swift overlayButtons).
        // If menu stays bright, confirms it's the glass overlays
        // that trigger the popover dim.
        if vm.blocks.isEmpty && !vm.locked {
            EmptyEditorState { vm.addBlock(type: .text) }
                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 0, trailing: 20))
                .moveDisabled(true).deleteDisabled(true)
        }

        blockRows

        AddBlockButton {
            insertion.isAtEnd = true
            showingBlockPicker = true
        }
            // Its row stays: it is the room under the last block, and the
            // text at the end of a leaf would move without it.
            .opacity(offersNewBlock ? 1 : 0)
            .disabled(!offersNewBlock)
            .listRowBackground(Color.clear).listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 70, trailing: 20))
            .moveDisabled(true).deleteDisabled(true)
    }

    /// What the leaf shows as it goes, for its card in Recents.
    private func photograph(_ list: UICollectionView, _ ruler: ReadingPlaceRuler) {
        // Away from the phone the card's page is narrower than the screen:
        // `PagePhotographer` draws it, and the reader's page is left alone.
        guard !PagePicture.isTooWide(list.bounds.size) else { return }
        guard PagePicture.width(onScreen: list.bounds.width) == list.bounds.width else { return }
        guard let readingSession, let picture = PagePicture.taken(
            of: list, ruler: ruler, paper: UIColor(leafPaper), isCovered: vm.cover != nil,
            followsAmbient: ReaderAppearance.parse(vm.readerSettings.themeAppearance) == .ambient)
        else { return }
        readingSession.left(vm.leafId, showing: picture, look: PageLook(
            settings: settings, ambient: ambientLight, width: list.bounds.width, textSize: textSize))
    }

    private var offersNewBlock: Bool { !vm.locked && !readerMode.isActive && !isSelecting }

    private struct ScrolledTo: Equatable {
        let offset: CGFloat
        let end: CGFloat
    }

    /// About three lines of body text.
    private static let roomUnderCaret: CGFloat = 72

    var documentList: some View {
        blockList
        // UIKit scrolls the caret just inside the safe area, flush with the
        // keyboard's bar. Raising that edge raises the caret; it ignores
        // `contentMargins`, and a scroll of our own would fight UIKit's.
        .safeAreaPadding(.bottom, keyboardVisible ? Self.roomUnderCaret : 0)
        .overlay(alignment: .bottom) {
            if keyboardVisible { TouchesToTheList().frame(height: Self.roomUnderCaret) }
        }
        .ignoresSafeArea(.container, edges: vm.cover == nil ? [] : .top)
        .onScrollGeometryChange(for: ScrolledTo.self) { geo in
            ScrolledTo(
                offset: geo.contentOffset.y + geo.contentInsets.top,
                end: geo.contentSize.height + geo.contentInsets.bottom + geo.contentInsets.top
                    - geo.containerSize.height)
        } action: { _, place in
            let offset = place.offset
            if !readerMode.isActive, !isSelecting { barGatherer.scrolled(to: offset, end: place.end) }
            // `onScrollGeometryChange` fires every frame while the
            // user drags. Unconditionally calling `withAnimation`
            // opens a SwiftUI transaction even when the bool flag
            // doesn't change, which compounds into per-frame jank
            // on docs with few blocks (no other expensive content
            // soaks the cost). Compare first, mutate only on the
            // boundary crossing.
            // Zone morte 40–60 pt, indispensable et non cosmétique.
            //
            // La grandeur comparée inclut `contentInsets.top` — et la
            // réaction la modifie : afficher le titre dans la barre, plus
            // `LeafNavBarMinimizationModifier` qui la redimensionne,
            // changent cet inset. Avec un seuil unique, se garer dessus
            // suffit à faire osciller le drapeau : chaque bascule déplace
            // l'inset, donc la mesure, donc rebascule.
            //
            // Hors transition ça s'amortit, chaque bascule attendant
            // l'image suivante. Pendant une transition d'onglet, tout est
            // enfermé dans un `layoutBelowIfNeeded` SYNCHRONE : plus de
            // frontière d'image, la boucle tourne sur place. Le profil
            // d'un gel réel montre exactement ce cycle —
            // `_updateSafeAreaInsets` → `UIScrollView.setSafeAreaInsets:`
            // → `_notifyDidScroll` → l'observateur de défilement de
            // SwiftUI → mise en page → et on recommence.
            //
            // Deux seuils rendent l'oscillation impossible : sortir
            // demande de traverser 20 pt, ce qu'un changement d'inset ne
            // produit jamais.
            let shouldShow = titleShouldEnterNavBar(offset: offset, currently: titleInNavBar)
            if shouldShow != titleInNavBar {
                withAnimation(.easeInOut(duration: 0.15)) {
                    titleInNavBar = shouldShow
                }
            }
            // Drop the spotlight as soon as the user takes over the scroll.
            // The 0.6s grace window lets our own programmatic scrollTo
            // settle without triggering this path.
            if let armedAt = spotlightArmedAt,
               Date().timeIntervalSince(armedAt) > 0.6,
               spotlightBlockId != nil {
                dismissSpotlight()
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .environment(\.editMode, $editMode)
        // « Lock a leaf when leaving it » can lock it from the background,
        // with blocks still selected: their actions must not outlive it.
        .onChange(of: vm.locked) { _, locked in if locked, isSelecting { leaveSelection() } }
        .macCreationToolbar()
        .navigationTitle("")
        .navigationBarTitleDisplayMode(.inline)
        // iOS 26 Liquid Glass : the toolbar background uses an adaptive
        // glass material that reads the surface underneath (cover image
        // or page) and re-vibrancies its symbols accordingly — exactly
        // what Mail does. Forcing `.dark` colorScheme on covered docs
        // used to make symbols white-on-white over light cover images.
        .toolbarBackground(.automatic, for: .navigationBar)
        // Gathered, the bar is empty, and SwiftUI takes an empty bar away: the
        // safe area loses its 54 pt, the page jumps by as much, that reads as a
        // scroll up, and the bar opens and gathers again, for ever.
        .toolbarVisibility(BarGatherer.isOffered ? .visible : .automatic, for: .navigationBar)
        .modifier(MacCoverUnderBar(hasCover: vm.cover != nil))
        .toolbar {
            if readerMode.isActive { readerToolbar }
            else if isSelecting { selectionToolbar }
            else { documentToolbar }
        }
        // Reader mode : the tab bar and the create bubble fade out where they
        // stand, and the navigation bar gives up its items but the way back
        // and the way out (`readerToolbar`). Hiding the back button turned off
        // the system's back swipes with it. Never `.toolbar(.hidden)`: it takes the bars out
        // of the layout, so the text moves, the blur they cast on both edges
        // goes with them, and nothing can animate it.
        .background(ReaderChromeFade(isHidden: readerMode.isActive).frame(width: 0, height: 0))
        .background(barCurtain.frame(width: 0, height: 0))
        // Its glass belongs to the whole bar: fading the button leaves an empty
        // disc. This turns off the system's back swipes while the bar is
        // gathered, and `BackSwipeEdge` answers in their place.
        .navigationBarBackButtonHidden(barGatherer.isGathered)
        // iOS 27 opt-in: the nav bar auto-minimises when the user scrolls
        // down through a long doc (Safari-style) and restores when they
        // reverse direction. iOS 26 falls back to the fixed nav bar (no-op).
        // On iPhone the leaf gathers its bar itself, to keep the lock
        // (`BarGathering`): the system cannot spare one item.
        // Never taken off, not even in reader mode: that rebuilt the list
        // and sent the reader back to the top of the leaf. The bar stays open
        // there: it holds the way out.
        .modifier(LeafNavBarMinimizationModifier(
            staysExpanded: BarGatherer.isOffered || isSelecting || readerMode.isActive))
        .onChange(of: readerMode.isActive || isSelecting) { barGatherer.spread() }
        .onChange(of: reduceMotion, initial: true) { barGatherer.reducesMotion = reduceMotion }
        // Dims the home indicator while reading.
        .persistentSystemOverlays(readerMode.isActive ? .hidden : .automatic)
        // Per-doc accent overrides the global setting for the whole
        // editor — toolbar buttons, swipe action buttons, the cursor
        // (UIKit reads the env tint), etc. all repaint when
        // `vm.accentColor` changes. Explicit `effectiveAccentColor`
        // call so `nil` falls back to `settings.accentColor`.
        .tint(effectiveAccentColor)
        // Books-style theme : tint the doc surface + force a matching
        // colorScheme so system widgets (cursor, scrollbar, blur)
        // align with the palette. `.original` is a no-op so iOS
        // light/dark continues to drive the look.
        .scrollContentBackground(.hidden)
// Fond peint a la racine du body (voir le ZStack la-bas) : la liste
        // reste transparente pour le laisser passer.
        .preferredColorScheme(effectiveTheme.effectiveColorScheme(darkVariant: effectiveThemeDarkVariant))
        // The theme (font family), the A− / A+ scale and the typography
        // overrides, read by every block row. The spacing values and the
        // margin only take effect when `customLayoutEnabled` is true; bold,
        // font and justify apply on their own. `ReaderThemePreview` sets the
        // same environment through the same modifier.
        .modifier(ReaderRenderingEnvironment(
            theme: effectiveTheme,
            fontScale: vm.readerSettings.fontScale,
            typography: ReaderTypographyOverrides(vm.readerSettings)))
        // SwiftUI `.preferredColorScheme` alone isn't enough when the
        // app-wide `applyAppearanceToWindows()` already pinned the
        // window's `overrideUserInterfaceStyle` — UIKit window
        // overrides supersede every SwiftUI view-level preference,
        // so `UIColor.label` inside the textViews stays on the
        // global scheme and the per-doc theme's body text ends up
        // unreadable (white text on a papier-light doc and the
        // reverse). Mirror the doc's effective scheme onto the window
        // while the editor is on screen, then restore the global
        // appearance when the user leaves.
        .onChange(of: effectiveTheme) { _, _ in
            syncWindowTheme()
            publishLeafColorScheme()
        }
        // Re-sync the window appearance when the user flips the
        // sun/moon toggle in the reader settings sheet — the leaf
        // bg/fg + keyboard appearance need to flip too.
        .onChange(of: effectiveThemeDarkVariant) { _, _ in
            syncWindowTheme()
            publishLeafColorScheme()
        }
        .onAppear {
            syncWindowTheme()
            publishLeafColorScheme()
            // Ouvre directement la sheet de personnalisation. Le menu de
            // débordement est un `UIMenu` UIKit, que `ImportUITests`
            // documente comme non automatisable de façon fiable sur
            // simulateur : sans ce raccourci, la sheet n'est atteignable
            // par aucun test ni aucune capture automatisée, et sa parité
            // avec Books ne peut être vérifiée que de mémoire.
            // Même famille que `--ui-test-data` / `--ui-test-clean`.
            if ProcessInfo.processInfo.arguments.contains("--ui-test-reader-customize") {
                showingReaderSettingsSheet = true
                showingCustomizeThemeSheet = true
            }
        }
        .onDisappear {
            // Clear the leaf-scoped scheme so the TabView's
            // `.preferredColorScheme` falls back to the global app
            // appearance once the user navigates back to a tab root.
            readerMode.activeLeafColorScheme = nil
        }
        // Capture a screenshot when the user navigates away — fuels
        // the tab switcher's Safari-style "live thumbnail at last
        // scroll position" preview. Lives in the body (invisible,
        // 0-sized) so its hosting VC's `viewWillDisappear` fires
        // exactly when the editor is still on screen for the final
        // frame.
        .background(BackSwipeEdge(isReadOnly: vm.locked) { dismiss() }.frame(width: 0, height: 0))
        .background(ReadingPlaceHost(
            vm: vm, session: readingSession, glimpse: glimpse,
            opensElsewhere: scrollToBlockId != nil,
            layout: ReadingLayout(theme: effectiveTheme, settings: vm.readerSettings, textSize: textSize),
            pause: readingPause,
            onLeaving: photograph
        ).frame(width: 0, height: 0))
        .background(LeafScreenshotHost(
            vm: vm, studio: .init(settings: settings, ambient: ambientLight, store: store, textSize: textSize)
        ).frame(width: 0, height: 0))
        .onScrollPhaseChange { _, phase in
            barGatherer.isFingerDriven = phase == .interacting || phase == .decelerating
            if phase == .interacting { vm.staysOpen = false }
            if phase == .idle { readingPause.note() }
        }
        .onReceive(NotificationCenter.default.publisher(
            for: Composer.popToDocNotification)) { note in
            // Breadcrumb tapped an ancestor. We need to clear
            // `pushedLeaf` on:
            //  - the target itself (so the NavStack pops the
            //    descendant chain rooted at its `navigationDestination`
            //    binding), AND
            //  - every doc strictly between target and current — even
            //    though they'll be unmounted, clearing defensively
            //    prevents a transient body re-eval from re-pushing
            //    the popped descendant while SwiftUI is still
            //    tearing the chain down. Needed at depth ≥ 3.
            guard let target = note.userInfo?["leafId"] as? String
            else { return }
            if target == vm.leafId || isDescendant(of: target) {
                pushedLeaf = nil
            }
        }
        .onReceive(NotificationCenter.default.publisher(
            for: Composer.docTitleChangedNotification)) { _ in
            // Some doc's title was just persisted — refresh our
            // copy of every doc's metadata so the breadcrumb walks
            // the chain with fresh titles. Cheap (in-memory + one
            // SQLite read) and only fires on actual title saves.
            if let all = try? vm.api.listLeaves() {
                docMetaById = Dictionary(uniqueKeysWithValues:
                    all.map { ($0.id, $0) })
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in
            withAnimation(.easeInOut(duration: 0.2)) { keyboardVisible = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            withAnimation(.easeInOut(duration: 0.2)) { keyboardVisible = false }
        }
        // PRO-61 : detect when the toolbar's overflow Menu popover is
        // on screen. iOS 26 presents menu popovers in their OWN
        // `UIWindow` (a private subclass that becomes key while the
        // popover is visible). We observe key-window changes : when
        // a new key window appears that isn't our main scene window,
        // a popover is showing → hide the glass overlays so the menu
        // renders bright. When our main window becomes key again,
        // the popover dismissed → restore the overlays.
        .onAppear {
            // Before load(): a leaf without its own settings renders with
            // the app-wide default from the first frame.
            vm.followDefaultReaderSettings(settings.defaultReaderSettings)
            vm.load()
            composer.currentContext = .leaf(id: vm.leafId)
            // Load every doc's metadata (root + sub-pages) so the
            // breadcrumb in the toolbar can walk the `parentLeafId`
            // chain. `store.leaves` only contains root pages.
            if let all = try? vm.api.listLeaves() {
                docMetaById = Dictionary(uniqueKeysWithValues:
                    all.map { ($0.id, $0) })
            }
            // Mark this doc as an open tab in the switcher. Done here
            // (in `onAppear`) rather than at NavigationLink build time
            // so SwiftUI body re-renders don't keep re-adding tabs the
            // user just closed via the Safari-style switcher.
            tabManager.markOpened(leafId: vm.leafId, api: vm.api)
            // One-shot migration: leaves created before the icon moved
            // to the Rust domain stored their emoji in UserDefaults. Carry
            // it over to the freshly-loaded leaf, then clear the legacy
            // entry so the migration runs at most once per doc.
            if vm.icon == nil,
               let legacy = UserDefaults.standard.string(forKey: iconKey) {
                vm.saveIcon(legacy)
                UserDefaults.standard.removeObject(forKey: iconKey)
            }
            // Same migration for the lock flag — was in UserDefaults, now
            // lives on Leaf.locked. Only migrate when the loaded doc is
            // NOT already locked (avoids clobbering imports which default to
            // locked = true on the Rust side).
            if !vm.locked, UserDefaults.standard.object(forKey: lockKey) != nil {
                let legacyLocked = UserDefaults.standard.bool(forKey: lockKey)
                if legacyLocked { vm.saveLocked(true) }
                UserDefaults.standard.removeObject(forKey: lockKey)
            }
        }
        // Settings → Rendering changed while this leaf is open: a leaf that
        // follows the default re-renders at once.
        .onChange(of: settings.defaultReaderSettings) { _, defaults in
            vm.followDefaultReaderSettings(defaults)
        }
        // « Apply to all leaves » ran — from this leaf, another one or
        // Settings: the library no longer holds this leaf's theme nor its
        // settings, so it drops them in memory too. Editors that are not on
        // screen reload them from the library when they reappear.
        .onChange(of: store.renderingResetCount) { _, _ in
            vm.followDefaultRenderingAfterReset(settings.defaultReaderSettings)
        }
        // Typing is persisted lazily: block edits land 300 ms after the last
        // keystroke (`saveBlock`'s burst debounce) and the title only on
        // end-editing. `onDisappear` flushes both — but it does NOT fire
        // when the app is backgrounded, so force-quitting from the app
        // switcher (or a jetsam kill) while the title field is focused lost
        // the entire title, plus the trailing burst of body typing.
        .onChange(of: scenePhase) { _, phase in
            guard phase != .active else { return }
            vm.flushAllBursts()
            vm.saveTitle()
            readingPause.note()
            // Not on `.inactive`: that is a glance at the control centre,
            // or a call that is declined.
            if phase == .background { lockIfLeft() }
        }
        .onDisappear {
            // A deleted leaf was written before it left: nothing to add.
            if !vm.isDeleted {
                vm.flushAllBursts()
                vm.saveTitle()
                lockIfLeft()
            }
            // Only reset the creation context to `.root` if it still
            // points at this doc. When the user pushes a sub-page,
            // SwiftUI may fire B.onAppear (set `.leaf(B)`)
            // before A.onDisappear here — blindly resetting would
            // clobber B's just-set context and any new leaf created
            // from inside B would land at the library root.
            if composer.currentContext == .leaf(id: vm.leafId) {
                composer.currentContext = .root
            }
            // Restore the global appearance — the doc's window theme
            // override only lives while the editor is on screen.
            settings.applyAppearanceToWindows()
            onDisappear?()
        }
        // When the bubble creates a child leaf from inside this doc, the
        // composer signals here. We flush pending edits, insert the Page
        // block via the VM (keeps blocks/snapshots in sync) and consume
        // the signal so it doesn't fire twice.
        .onChange(of: composer.pendingChildPage) { _, pending in
            guard let pending, pending.parentLeafId == vm.leafId else { return }
            vm.flushAllBursts()
            vm.addChildLeafBlock(childLeafId: pending.childLeafId)
            composer.pendingChildPage = nil
        }
        .modifier(BlockInsertionChoosers(
            vm: vm, insertion: $insertion, isChoosingKind: $showingBlockPicker,
            onKind: { insertBlock($0, atEnd: insertion.isAtEnd) }, onLeafCreated: store.load))
        // The corpus may have changed since the verses were quoted. Rust
        // fetches at most the manifest (cached five minutes) unless a book
        // actually changed.
        .task(id: vm.leafId) { await vm.refreshVerses() }
        // The Publish sheet sits behind the UIKit overflow menu, which UI
        // tests cannot drive reliably (cf. `--ui-test-reader-customize`).
        // `.task`, not `onAppear`: presenting from `onAppear` reopens the
        // update recursion documented in CLAUDE.md.
        .task {
            let args = ProcessInfo.processInfo.arguments
            if args.contains("--ui-test-published") {
                publishing?.seedUITestPublication(leafId: vm.leafId)
            }
            if args.contains("--ui-test-publish-sheet") {
                showingPublishSheet = true
            }
        }
        .task {
            guard UITestImageSeed.insertsImage || UITestImageSeed.setsCover,
                  let photo = UITestImageSeed.heicPhoto() else { return }
            if UITestImageSeed.insertsImage { await vm.addImage(photo, afterId: nil) }
            if UITestImageSeed.setsCover {
                await vm.saveCoverImage(data: photo.data, fileExtension: photo.fileExtension)
            }
        }
        .task {
            if UITestImageSeed.insertsScreenshot, let picture = UITestImageSeed.phoneScreenshot() {
                await vm.addImage(picture, afterId: nil)
            }
            if UITestVerseSeed.isRequested { vm.addVerse(UITestVerseSeed.passage, afterId: nil) }
        }
        .task {
            if UITestParitySeed.isRequested {
                vm.seedPreviewParity(paragraphSpacing: UITestParitySeed.paragraphSpacing)
            }
            if UITestBlockKindsSeed.isRequested { await vm.seedEveryBlockKind() }
            if UITestVideoSeed.isRequested { await vm.seedVideos() }
        }
        .sheet(isPresented: $showingProperties, onDismiss: store.load) {
            LeafPropertiesSheet(vm: vm)
                .presentationDetents([.medium, .large])
        }
        // The leaf bound, moved or unbound, or its book's settings changed.
        .onChange(of: store.loadGeneration) { vm.refreshProperties() }
        .sheet(isPresented: $showingPublishDateSheet) {
            LeafPublishDateSheet(
                createdAt: vm.createdAt,
                publishedAt: vm.publishedAt,
                onSave: { iso in vm.savePublishedAt(iso) }
            )
            .presentationDetents([.medium, .large])
        }
        .sheet(isPresented: $showingPublishSheet) {
            // Passed in, not read from the environment: an iOS 26 sheet
            // does not reliably inherit it (cf. BackupView).
            if let publishing {
                PublishLeafSheet(
                    center: publishing,
                    api: vm.api,
                    leafId: vm.leafId,
                    prepare: { vm.flushAllBursts() }
                )
                .presentationDetents([.medium, .large])
            }
        }
        .sheet(isPresented: $showingAttachToBookSheet) {
            BindLeafToBookSheet(leafId: vm.leafId)
                .environment(messages)
                .environment(store)
                .presentationDetents([.large])
        }
        .sheet(isPresented: $showingReaderSettingsSheet, onDismiss: restoreScreenBrightness) {
            readerSettingsSheet
        }
        .alert("Error", isPresented: Binding(
            get: { vm.errorMessage != nil },
            set: { if !$0 { vm.errorMessage = nil } }
        )) {
            Button("OK") { vm.errorMessage = nil }
        } message: { Text(vm.errorMessage ?? "") }
        .alert("Delete this leaf?", isPresented: $isConfirmingDeletion) {
            Button("Delete", role: .destructive, action: deleteAndLeave)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It will move to the trash.")
        }
        // Vault mode: the editor-versus-disk choice, and iCloud's conflict
        // versions (PHASE-2-VAULT-APP § 4).
        .modifier(LeafConflictModifier(vm: vm, store: store))
        // Internal-link navigation: tapping a `pinkha://leaf/{uuid}` link in
        // a block pushes a fresh LeafView onto the same NavigationStack.
        // The destination view runs through `onAppear { vm.load() }`, so the
        // target leaf loads from SQLite without any extra plumbing.
        .navigationDestination(item: $pushedLeaf) { pushed in
            // A sub-page or a mention may itself be a leaf of a book.
            OpenedLeaf(leafId: pushed.id, api: vm.api, scrollToBlockId: pushed.blockId)
                // Mention-link pushes are editorial navigation — a Books-style
                // crossfade reads better than a hard slide. The list-driven
                // push in `LibraryView` keeps its zoom (Notes-style tile
                // expansion, more physical). iOS 26 falls back to the
                // default push transition.
                .modifier(MentionLinkCrossFadeModifier())
        }
    }

    // ── Helpers ───────────────────────────────────────────────────

    /// Fades out the search-hit spotlight, restoring the rest of the doc
    /// Mirrors the doc's effective Books-theme `colorScheme` onto the
    /// window's UIKit `overrideUserInterfaceStyle`. SwiftUI's
    /// `.preferredColorScheme` alone can't beat the window-level
    /// override `applyAppearanceToWindows()` already sets at app
    /// startup, so `UIColor.label` inside the editor's `UITextView`s
    /// would otherwise stay on the global scheme — making the
    /// per-doc theme's body text unreadable. When the theme is
    /// `.original` (no explicit scheme), fall back to whatever the
    /// global appearance setting wants.
    func syncWindowTheme() {
        let style: UIUserInterfaceStyle
        switch effectiveTheme.effectiveColorScheme(darkVariant: effectiveThemeDarkVariant) {
        case .light: style = .light
        case .dark:  style = .dark
        case nil, .some(_):
            switch settings.appearance {
            case .system: style = .unspecified
            case .light, .parchment: style = .light
            case .dark:   style = .dark
            }
        }
        // Short-circuit when the key window already has the right
        // style — `overrideUserInterfaceStyle = …` forces a layout
        // pass on every descendant view, and re-doing it on every
        // body re-eval (including the snapshot SwiftUI takes when
        // the app goes to background) is what made the global
        // re-render visibly slow at app-quit time.
        let windows = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .flatMap(\.windows)
        if windows.first?.overrideUserInterfaceStyle == style { return }
        // Match `AppSettings.applyAppearanceToWindows` : animate the
        // override flip so the NavStack-↔-home transition looks
        // smooth instead of snapping into the new colour scheme.
        UIView.animate(withDuration: 0.25) {
            windows.forEach { $0.overrideUserInterfaceStyle = style }
        }
    }

    /// Publishes the leaf's effective `ColorScheme` to the shared
    /// `ReaderMode` so `ContentView` can mirror it onto the TabView
    /// via `.preferredColorScheme`. Without this, the bottom-accessory
    /// bar (CreateBubble) lives in the parent's SwiftUI environment
    /// and its `.primary` foregrounds resolve to the GLOBAL color
    /// scheme — yielding dark icons on dark glass when the app is in
    /// light mode and the leaf is in a dark theme.
    func publishLeafColorScheme() {
        let darkVariant = effectiveThemeDarkVariant
        let scheme = effectiveTheme.effectiveColorScheme(darkVariant: darkVariant)
        // For `.original` (no theme override), publish nil so the tab
        // bar follows the global appearance — not a synthesised value
        // from the dark-variant toggle alone.
        readerMode.activeLeafColorScheme = scheme
    }

    /// to full clarity. Safe to call when no spotlight is active.
    func dismissSpotlight() {
        guard spotlightBlockId != nil else { return }
        withAnimation(.easeOut(duration: 0.3)) {
            spotlightBlockId = nil
        }
        spotlightArmedAt = nil
    }

    static func lockKeyFor(leafId: String) -> String { "leaf.locked.\(leafId)" }
    static func iconKeyFor(leafId: String) -> String { "leaf.icon.\(leafId)" }
}
