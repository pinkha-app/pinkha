import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaRichText
import PinkhaComposer

// ── Toolbar and overlay buttons ───────────────────────────────────────────────

public extension LeafView {

    /// Resolves the accent the editor should paint with. A per-doc
    /// `accentColor` overrides the app-wide setting; `nil` (the default
    /// for any pre-existing doc) inherits from `AppSettings`. Computed
    /// fresh on every body re-eval so flipping the per-doc choice
    /// repaints the toolbar / chrome immediately.
    var effectiveAccentColor: Color {
        if let name = vm.accentColor {
            return Color(uiColor: uiColorFromName(name))
        }
        return settings.accentColor
    }

    /// Resolved Books-style theme — per-doc override wins, otherwise
    /// the global setting. Drives the editor's background colour,
    /// foreground colour, optional bold base font, and a forced
    /// colorScheme for system widgets to match the palette.
    var effectiveTheme: AppSettings.Theme {
        if let raw = vm.theme,
           let theme = AppSettings.Theme(rawValue: raw) {
            return theme
        }
        return settings.theme
    }

    /// Resolves the active dark-variant flag from the 5-way appearance
    /// enum stored on the leaf (`Light / Dark / Match Device / Match
    /// Surroundings / Match Settings`). `Match Settings` reads the
    /// app-wide `settings.themeDarkVariant` ; `Match Device` and the
    /// (placeholder) `Match Surroundings` read the device trait.
    /// Read by every site that needs to know whether the theme's
    /// dark palette should apply.
    /// Device's true userInterfaceStyle, ignoring window overrides —
    /// what "Match Device" resolves to. iOS Settings → Display &
    /// Brightness.
    var deviceIsDark: Bool {
        UITraitCollection.deviceUserInterfaceStyle == .dark
    }

    /// Resolved app-wide appearance — what "Match Settings" resolves
    /// to. Reads `AppSettings.appearance` (system / light / dark) and
    /// falls back to the device for `.system`. This is the override
    /// that drives the app's chrome (window `overrideUserInterfaceStyle`),
    /// NOT the separate `themeDarkVariant` toggle (which is per-leaf
    /// theme palette state, not an appearance preference).
    var appWideIsDark: Bool {
        switch settings.appearance {
        case .light:  return false
        case .dark:   return true
        case .system: return deviceIsDark
        }
    }

    /// Resolved "is the room dark?" — drives `ReaderAppearance.ambient`
    /// ("Match Surroundings"). Read from the app-wide `AmbientLight`
    /// monitor, which thresholds `UIScreen.brightness` (no public
    /// ambient-light API on iOS).
    var ambientIsDark: Bool { ambientLight.isDark }

    var effectiveThemeDarkVariant: Bool {
        let mode = ReaderAppearance.parse(vm.readerSettings.themeAppearance)
        return mode.effectiveDark(
            systemIsDark: deviceIsDark,
            settingsIsDark: appWideIsDark,
            ambientIsDark: ambientIsDark
        )
    }

    /// Keyboard appearance derived from the effective theme — light
    /// keyboard for light backgrounds, dark for dark, `.default` for
    /// the system-matching `.original` theme. Plumbed onto every
    /// editor's UITextView so the keyboard window (which sits in its
    /// own UIWindow and ignores our app-window override) stays in
    /// sync with the doc surface.
    var effectiveKeyboardAppearance: UIKeyboardAppearance {
        switch effectiveTheme.effectiveColorScheme(darkVariant: effectiveThemeDarkVariant) {
        case .light: return .light
        case .dark:  return .dark
        default:     return .default
        }
    }

    @ToolbarContentBuilder
    var documentToolbar: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            // The principal slot fades in once the user scrolls past
            // the inline title (~60 pt). Shows the current doc title
            // alone for root pages, OR a Notion-style breadcrumb
            // (Parent › Child › This) for nested sub-pages — tap on
            // any segment dismisses back to that ancestor.
            titleBubble
                // The opacity / offset animation went away with the
                // conditional creation above — the bubble now slides
                // in from the principal slot via SwiftUI's default
                // transition when the `if` flips on. Keeping the
                // `.animation` modifier on the toolbar item caused
                // an extra body re-eval per scroll frame for nothing.
                .transition(.opacity.combined(with: .offset(y: 8)))
        }
        if !barGatherer.isLockOnPage {
            ToolbarItem(placement: .primaryAction) {
                lockButton
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                        barButtonWidths[.lock] = frame.width
                        if !barGatherer.isGathered { lockInBar = frame }
                    }
            }
        }
        if !barGatherer.isGathered { controlsBesideLock }
    }

    private var lockButton: some View {
        LockToolbarButton(
            locked: vm.locked,
            accent: effectiveAccentColor
        ) {
            Haptic.toggle()
            let newLocked = !vm.locked
            withAnimation(ReaderMode.motion) {
                // Apply UI side-effects of locking *before* the save
                // round-trip — they only depend on `newLocked` and would
                // race the observation re-render otherwise.
                if newLocked {
                    focusTitle = false; showingBlockPicker = false
                    vm.stopNavigationRepeat()
                }
                // VM is the source of truth for the lock flag now —
                // persists to SQLite via the FFI + registers undo.
                vm.saveLocked(newLocked)
            }
        }
    }

    /// The lock of the gathered bar, where the bar had it, in the same glass.
    /// It leaves towards its place in the spread bar, which fades in: a lock is
    /// on screen all along.
    var lockOnPage: some View {
        GeometryReader { page in
            let size: CGFloat = 44, margin: CGFloat = 16
            let place = page.frame(in: .global)
            if barGatherer.isLockOnPage {
                lockButton
                    .font(.system(size: 17, weight: .medium))
                    .imageScale(.large)
                    .frame(width: size, height: size)
                    .contentShape(Circle())
                    .glassEffect(.regular.interactive(), in: .circle)
                    .transition(.asymmetric(
                        insertion: .identity,
                        removal: .opacity.combined(with: .offset(
                            x: reduceMotion ? 0 : lockInBar.midX - (place.maxX - margin - size / 2)))))
                    .padding(.trailing, margin)
                    .frame(maxWidth: .infinity, alignment: .trailing)
                    .offset(y: lockInBar.midY - size / 2 - place.minY)
            }
        }
        .ignoresSafeArea(edges: .top)
    }

    /// What gathers into the lock when the page scrolls down.
    @ToolbarContentBuilder
    private var controlsBesideLock: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Button {
                Haptic.toggle()
                enterSelection()
            } label: {
                Image(systemName: "arrow.up.arrow.down")
            }
            .accessibilityLabel("Select and move blocks")
            .accessibilityIdentifier("select-blocks")
            // Neutral chrome — override the TabView's accent that
            // propagates through the env.
            .tint(.primary)
            .disabled(vm.locked)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { barButtonWidths[.select] = $0 }
        }
        // PRO-61 : UIKit bridge. SwiftUI Menu's popover gets dimmed by
        // iOS 26 when a `.glassEffect()` overlay is visible below, and
        // SwiftUI exposes no way to track Menu open/close (so we can't
        // hide the overlays at the right moment from SwiftUI alone).
        // `LeafOverflowMenuButton` wraps a `UIButton` with a UIKit
        // `UIMenu` and uses `UIDeferredMenuElement.uncached` as a
        // lifecycle spy — its provider closure fires on every
        // presentation, giving us a reliable `onMenuOpen` signal.
        // Combined with `.menuActionTriggered` for dismiss-on-select
        // and an 8 s fallback timer for tap-outside dismissal, we
        // flip `isOverflowMenuOpen` precisely enough to hide the
        // UndoRedoPill while the popover is on screen — making
        // the menu render bright.
        // A published leaf says so, quietly: a secondary globe that opens
        // the Publish sheet.
        if isPublishedToWeb {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    showingPublishSheet = true
                } label: {
                    Image(systemName: "globe")
                        .foregroundStyle(.secondary)
                }
                .tint(.primary)
                .accessibilityLabel("Published to the web")
                .accessibilityIdentifier("published-indicator")
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { barButtonWidths[.published] = $0 }
            }
        }
        ToolbarItem(placement: .primaryAction) {
            let isPinned = (store.allLeaves
                .first(where: { $0.id == vm.leafId })?.pinnedAt ?? "")
                .isEmpty == false
            LeafOverflowMenuButton(
                isLocked: vm.locked,
                isPinned: isPinned,
                accentColorName: vm.accentColor,
                textDirection: vm.textDirection,
                theme: vm.theme,
                settingsThemeLabel: settings.theme.labelString,
                availableThemes: AppSettings.Theme.allCases.map { ($0.rawValue, $0.labelString) },
                accentPalette: BlockColorOption.palette,
                onToggleLock: { withAnimation(ReaderMode.motion) { vm.saveLocked(!vm.locked) } },
                onTogglePin: {
                    store.setLeafPinned(leafId: vm.leafId, pinned: !isPinned)
                },
                onSetAccent: { vm.saveAccentColor($0) },
                onSetTextDirection: { vm.saveTextDirection($0) },
                onSetTheme: { vm.saveTheme($0) },
                onShowPublishDate: { showingPublishDateSheet = true },
                onShowProperties: vm.properties?.cells.isEmpty == false ? { showingProperties = true } : nil,
                onShowAttachToBook: { showingAttachToBookSheet = true },
                onToggleReaderMode: { readerMode.toggle() },
                onShowReaderSettings: { showingReaderSettingsSheet = true },
                onShare: { sourceView in
                    presentShareSheet(sourceView: sourceView)
                },
                onShareText: { sourceView in
                    presentTextShareSheet(sourceView: sourceView)
                },
                offersPublishing: publishing?.offersPublishing ?? false,
                isPublished: isPublishedToWeb,
                onShowPublish: { showingPublishSheet = true },
                onMenuOpen: { isOverflowMenuOpen = true },
                onMenuClose: { isOverflowMenuOpen = false }
            )
            .frame(width: 44, height: 44)
            .accessibilityLabel("Leaf options")
        }
    }

    /// What stands beside the back button in reader mode: the way out, standing
    /// where « … » stood. An item of the bar rather than a floating button, so
    /// the system places it, and shrinks the group into it and grows it back.
    @ToolbarContentBuilder
    var readerToolbar: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Button { readerMode.exit() } label: {
                // The bar draws its glass 8 pt wider than the item: 36 makes
                // a circle of 44, and all of it answers to touch.
                // The glyph has a width of its own: left to the text size, it
                // would outgrow the circle, which does not follow it.
                Image(systemName: "eyeglasses.slash")
                    .resizable()
                    .scaledToFit()
                    .frame(width: 28)
                    .frame(width: 36, height: 36)
                    .contentShape(Circle().inset(by: -4))
                    .contentShape(.accessibility, Circle().inset(by: -4))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(readerMode.automaticLeafId == nil
                ? "Exit reader mode"
                : "Exit reader mode and unlock the leaf")
        }
    }

    /// Generic SwiftUI `Binding` that reads / writes a single field
    /// of `vm.readerSettings` and persists through `saveReaderSettings`
    /// on every set. Used by `ReaderThemeCustomizationSheet` so each
    /// slider toggle flows directly to Rust.
    func readerSettingsBinding<Value>(_ keyPath: WritableKeyPath<LeafReaderSettings, Value>) -> Binding<Value> {
        Binding(
            get: { vm.readerSettings[keyPath: keyPath] },
            set: { newValue in
                var s = vm.readerSettings
                s[keyPath: keyPath] = newValue
                vm.saveReaderSettings(s)
            }
        )
    }

    /// True when the leaf's `readerSettings` exactly matches the
    /// active theme's factory defaults — drives the Reset button's
    /// disabled state in the customize sheet (Apple Books pattern).
    /// Compared field-by-field : font_scale + font_family (Original
    /// = nil) + bold + line/letter/word spacing + margin + justify
    /// + custom-layout flag. Ignores `themeDarkVariant` since it's
    /// a separate axis (sun/moon toggle, not part of typography).
    /// A theme picked from either reader sheet. The leaf stores it only
    /// when it differs from the app-wide theme (`RenderingDefaults`), and
    /// takes its typography, as Apple Books does — the size, the font and
    /// the appearance stay the reader's.
    func selectReaderTheme(_ choice: AppSettings.Theme) {
        vm.saveTheme(RenderingDefaults.leafThemeKey(for: choice, appTheme: settings.theme))
        vm.saveReaderSettings(vm.readerSettings.withFactoryTypography(of: choice))
    }

    /// « Apply to all leaves »: this leaf's rendering, as the Customize
    /// Theme sheet shows it, becomes the default, and every leaf drops its
    /// own. Read before anything changes, since setting the app-wide theme
    /// moves `effectiveTheme` for a leaf that inherits it.
    func applyRenderingToAllLeaves() -> UInt32? {
        let theme = effectiveTheme
        let shown = vm.readerSettings
        let count = RenderingDefaults.applyToAllLeaves(
            theme: theme, readerSettings: shown, settings: settings, store: store)
        vm.followDefaultRenderingAfterReset(settings.defaultReaderSettings)
        return count
    }

    var isAtThemeFactoryDefaults: Bool {
        let s = vm.readerSettings
        let t = effectiveTheme
        return s.fontScale == 1.0
            && s.fontFamily == nil
            && s.bold == t.defaultBold
            && s.lineSpacing == t.defaultLineSpacing
            && s.paragraphSpacing == ReaderTypographyOverrides.defaultParagraphSpacing
            && s.letterSpacing == 0.0
            && s.wordSpacing == 0.0
            && s.marginScale == 0.0
            && s.justify == t.defaultJustify
            && s.customLayoutEnabled == t.defaultCustomLayoutEnabled
    }

    /// Presents a `UIActivityViewController` rooted in the overflow
    /// button. The UIKit menu can't host a SwiftUI `ShareLink`, so
    /// the Share action surfaces the system share sheet imperatively.
    /// Sends a copy of this leaf — sub-pages and covers included — as a
    /// `.pinkha` file another Pinkha opens. It used to share a
    /// `pinkha://leaf/<id>` link, which only ever opened on the device
    /// that held the leaf: the recipient got a dead link.
    /// This leaf has a public page (its token is in the Keychain).
    var isPublishedToWeb: Bool {
        publishing?.publication(for: vm.leafId) != nil
    }

    func presentShareSheet(sourceView: UIView) {
        vm.flushAllBursts()
        let title = vm.title.isEmpty ? String(localized: "Untitled") : vm.title
        guard let bundle = tryCatch(into: &vm.errorMessage, {
            try LeafSharing.makeBundle(api: vm.api, leafId: vm.leafId, title: title)
        }) else { return }
        let folder = bundle.file.deletingLastPathComponent()
        let share = {
            present([bundle.file], from: sourceView) { try? FileManager.default.removeItem(at: folder) }
        }
        guard !bundle.leftOut.isEmpty else { return share() }
        // Said before the sheet: what is sent is not the whole leaf.
        let names = bundle.leftOut.formatted(.list(type: .and))
        let warning = UIAlertController(
            title: String(localized: "Too big to be sent"),
            message: String(localized: "A shared leaf holds 256 MB at most. Without its video: \(names)."),
            preferredStyle: .alert)
        warning.addAction(UIAlertAction(title: String(localized: "Cancel"), style: .cancel) { _ in
            try? FileManager.default.removeItem(at: folder)
        })
        warning.addAction(UIAlertAction(title: String(localized: "Share Without It"), style: .default) { _ in share() })
        topmostController?.present(warning, animated: true)
    }

    /// The leaf as Markdown text, for Messages, Mail, Notes and the rest.
    func presentTextShareSheet(sourceView: UIView) {
        vm.flushAllBursts()
        guard let text = tryCatch(into: &vm.errorMessage, {
            try vm.api.exportLeafMarkdown(leafId: vm.leafId)
        }) else { return }
        present([text], from: sourceView, onDone: nil)
    }

    private func present(_ items: [Any], from sourceView: UIView, onDone: (() -> Void)?) {
        let avc = UIActivityViewController(activityItems: items, applicationActivities: nil)
        avc.completionWithItemsHandler = { _, _, _, _ in onDone?() }
        avc.popoverPresentationController?.sourceView = sourceView
        avc.popoverPresentationController?.sourceRect = sourceView.bounds
        topmostController?.present(avc, animated: true)
    }

    /// The share sheet stacks above any open sheet (sub-leaf editor, etc.).
    private var topmostController: UIViewController? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let root = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController
        var presenter = root
        while let next = presenter?.presentedViewController { presenter = next }
        return presenter
    }

    /// Whether `vm.leafId` is somewhere below `targetId` in the
    /// `parentLeafId` tree (used by the popToDoc handler to defensively
    /// clear pushedLeaf on every doc between the target and current).
    /// No depth cap — `seen` is the cycle guard, so legitimate trees
    /// can nest arbitrarily deep. Walk stops only on a cycle or root.
    func isDescendant(of targetId: String) -> Bool {
        var currentId = vm.leafId
        var seen: Set<String> = [currentId]
        while let meta = docMetaById[currentId],
              let parentId = meta.parentLeafId,
              !seen.contains(parentId) {
            if parentId == targetId { return true }
            seen.insert(parentId)
            currentId = parentId
        }
        return false
    }

    /// Walks up the `parentLeafId` chain via `store.leaves` to build
    /// the breadcrumb. Root → … → this doc. Returns `[self]` for root
    /// pages (single segment, rendered as a plain title bubble).
    private var breadcrumbPath: [LeafMetaFfi] {
        // `docMetaById` is loaded on appear from `listLeaves()`
        // (includes sub-pages, unlike `store.leaves` which is
        // root-only). Until it's populated, no breadcrumb is shown.
        guard var node = docMetaById[vm.leafId] else { return [] }
        var path: [LeafMetaFfi] = [node]
        var seen: Set<String> = [node.id]
        while let parentId = node.parentLeafId,
              let parent = docMetaById[parentId],
              !seen.contains(parent.id) {
            path.insert(parent, at: 0)
            seen.insert(parent.id)
            node = parent
        }
        return path
    }

    @ViewBuilder
    private var titleBubble: some View {
        // Skip the whole bubble — including the iOS 26 `.glassEffect`
        // backdrop blur, which is composited even when the parent's
        // opacity is 0 — until the user actually scrolls past the
        // inline title. The previous `.opacity(titleInNavBar ? 1 : 0)`
        // hid it visually but kept the expensive blur layer alive on
        // every scroll frame. Now the entire view tree only exists
        // when it has something to show.
        if !titleInNavBar || barGatherer.isGathered {
            EmptyView()
        } else {
            titleBubbleContent
        }
    }

    /// The bar lays its title out at the width it asks for, and lets it slide
    /// under the buttons when that is too much.
    ///
    /// Widths, not positions: the buttons' position is not to be trusted
    /// while the bar comes out of full text.
    private var titleRoom: CGFloat? {
        guard let pageWidth else { return nil }
        let shown: [BarButton] = isPublishedToWeb ? [.lock, .select, .published, .options] : [.lock, .select, .options]
        let margin: CGFloat = 16, gap: CGFloat = 8, button: CGFloat = 44
        let group = shown.reduce(12 + 16 * CGFloat(shown.count - 1)) { $0 + (barButtonWidths[$1] ?? button) }
        return max(pageWidth - 2 * (margin + gap) - button - group, 60)
    }

    @ViewBuilder
    private var titleBubbleContent: some View {
        let path = breadcrumbPath
        if path.count > 1 {
            // Breadcrumb : tap any ancestor segment to dismiss back to
            // it. Truncates each segment so the bubble fits on screen
            // even with long titles.
            HStack(spacing: 4) {
                ForEach(path.dropLast(), id: \.id) { meta in
                    Button {
                        NotificationCenter.default.post(
                            name: Composer.popToDocNotification,
                            object: nil,
                            userInfo: ["leafId": meta.id])
                    } label: {
                        Text(meta.titlePlain.isEmpty ? "Untitled" : meta.titlePlain)
                            .font(.pinkha(.subheadline))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    .buttonStyle(.plain)
                    Image(systemName: "chevron.right")
                        .font(.pinkha(.caption2))
                        .foregroundStyle(.tertiary)
                }
                ownTitle.layoutPriority(1)
            }
            .modifier(TitleCapsule(room: titleRoom))
        } else {
            ownTitle.modifier(TitleCapsule(room: titleRoom))
        }
    }

    private var ownTitle: some View {
        Button { readingPause.goToTop(!reduceMotion) } label: {
            Group {
                if vm.title.isEmpty {
                    Text("Untitled")
                } else {
                    Text(vm.title)
                }
            }
            .font(.pinkha(.subheadline).weight(.semibold))
            .lineLimit(1)
            .foregroundStyle(.primary)
            .frame(minHeight: 36)
            .contentShape(Rectangle().inset(by: -12))
        }
        .buttonStyle(.plain)
        .accessibilityHint("Goes back to the top of the leaf")
        .accessibilityIdentifier("leaf-bar-title")
    }

    private var floatingButtonTransition: AnyTransition {
        reduceMotion ? .opacity : .offset(y: ReaderChromeMotion.rise).combined(with: .opacity)
    }

    @ViewBuilder
    var overlayButtons: some View {
        // Reader mode hides every chrome surface — the undo/redo
        // pill is an interactive control, so it
        // belongs in the "hidden" set. Re-enter via the multi-finger
        // long-press or the root-level eyeglasses.slash button.
        //
        // **`!isOverflowMenuOpen` guard (PRO-61 workaround)** : iOS 26
        // dims menu popovers whenever a `.glassEffect()` overlay is
        // visible underneath them — the "glass-on-glass" stacking the
        // system avoids defensively. Wrapping the overlays in a
        // `GlassEffectContainer` didn't fix it (verified by bisect on
        // 2026-06-26). The cleanest workaround is to hide the
        // UndoRedoPill while the overflow popover is on screen, which
        // is exactly when the dim would happen. The pill comes back
        // immediately on dismissal — short-lived flicker is invisible.
        if isSelecting && !readerMode.isActive {
            BlockSelectionBar(selectedCount: selectedBlocks.count,
                              skippedCount: skippedBlockCount,
                              copiedCount: copiedBlockCount,
                              onAction: applyToSelection, onCopy: copySelection)
                // Out of the way of the finger: a drop needs the list under it.
                .opacity(draggedBlock == nil ? 1 : 0)
                .allowsHitTesting(draggedBlock == nil)
                .frame(maxWidth: .infinity)
                .padding(.bottom, 8)
                .transition(.opacity)
        }
        if !readerMode.isActive && !isOverflowMenuOpen {
            if !vm.locked && editMode == .inactive && !keyboardVisible {
                UndoRedoPill(canUndo: vm.canUndo, canRedo: vm.canRedo,
                             onUndo: { vm.undo() }, onRedo: { vm.redo() })
                    .padding(.trailing, 24)
                    .padding(.bottom, 8)
                    .transition(floatingButtonTransition)
            }
        }
    }
}

enum BarButton { case lock, select, published, options }

private struct TitleCapsule: ViewModifier {
    let room: CGFloat?

    func body(content: Content) -> some View {
        AtMost(width: room) {
            content
                .padding(.horizontal, 12)
                .frame(minHeight: 36)
        }
        .glassEffect(.regular.interactive(), in: Capsule(style: .continuous))
    }
}

/// `frame(maxWidth:)` would stretch a short title to that width.
private struct AtMost: Layout {
    let width: CGFloat?

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        subviews.first?.sizeThatFits(capped(proposal)) ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }

    private func capped(_ proposal: ProposedViewSize) -> ProposedViewSize {
        guard let width else { return proposal }
        return ProposedViewSize(width: min(proposal.width ?? .infinity, width), height: proposal.height)
    }
}
