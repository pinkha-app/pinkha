import PinkhaComposer
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import PinkhaRichText
import SwiftUI
import UIKit

extension PagePicture {
    /// The scale of what is kept: enough for a card that grows into the
    /// screen, for less than half the pixels.
    private static let scale: CGFloat = 2
    /// What stays above the first line of a card.
    private static let breath: CGFloat = 10
    /// The page a card shows away from the phone: an iPhone's. Taken at the
    /// width of a Mac window, the text of a 165 pt card was unreadable (#630).
    static let cardPageWidth: CGFloat = 390

    /// The width a card's page is drawn at. On the phone, the screen's: the
    /// card is the page as it was read.
    static func width(onScreen screenWidth: CGFloat, idiom: UIUserInterfaceIdiom) -> CGFloat {
        idiom == .phone ? screenWidth : cardPageWidth
    }

    @MainActor
    public static func width(onScreen screenWidth: CGFloat) -> CGFloat {
        width(onScreen: screenWidth, idiom: UIDevice.current.userInterfaceIdiom)
    }

    /// A phone on its side takes no picture: a page that wide is tiny text in
    /// a card, over empty room (#781). The card keeps the one it has until
    /// the phone is upright.
    static func isTooWide(_ screen: CGSize, idiom: UIUserInterfaceIdiom) -> Bool {
        idiom == .phone && screen.width > screen.height
    }

    @MainActor
    static func isTooWide(_ screen: CGSize) -> Bool {
        isTooWide(screen, idiom: UIDevice.current.userInterfaceIdiom)
    }

    /// The list as it stands, on its paper, without the bars over it.
    @MainActor
    static func taken(
        of list: UICollectionView, ruler: ReadingPlaceRuler, paper: UIColor, isCovered: Bool, followsAmbient: Bool
    ) -> PagePicture? {
        let size = list.bounds.size
        guard size.width > 0, size.height > 0 else { return nil }
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.opaque = true
        let image = UIGraphicsImageRenderer(size: size, format: format).image { context in
            paper.resolvedColor(with: list.traitCollection).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            context.cgContext.translateBy(x: -list.bounds.minX, y: -list.bounds.minY)
            list.layer.render(in: context.cgContext)
        }
        // A cover starts at the very top of the page.
        let showsCover = isCovered && ruler.isAtTop
        return PagePicture(
            image: image, headroom: showsCover ? 0 : max(0, ruler.readingLine - breath),
            pageWidth: size.width, followsAmbient: followsAmbient)
    }
}

/// Draws the page of a card that has no picture, or an old one: the leaf's
/// own rows, at the place its reader was, under the app's screens where
/// nothing shows.
///
/// One page at a time, with room to breathe between two, and none while
/// something moves on screen: a page costs a few frames.
@MainActor
public final class PagePhotographer {
    @MainActor
    public struct Studio {
        let settings: AppSettings
        let ambient: AmbientLight
        let store: PinkhaStore
        let textSize: DynamicTypeSize

        public init(settings: AppSettings, ambient: AmbientLight, store: PinkhaStore, textSize: DynamicTypeSize) {
            self.settings = settings
            self.ambient = ambient
            self.store = store
            self.textSize = textSize
        }

        func look(width: CGFloat) -> PageLook {
            PageLook(settings: settings, ambient: ambient, width: width, textSize: textSize)
        }
    }

    private let pictures: CardPictures
    private var work: Task<Void, Never>?
    /// Something moves on screen: no page now.
    public var isHeld = false
    /// A card whose page could not be drawn is not asked again and again.
    private var failed: Set<String> = []

    public init(pictures: CardPictures) { self.pictures = pictures }

    /// Brings the pictures of `cards` up to date, the first ones first.
    /// Another call replaces what was left of this one.
    public func photograph(_ cards: [RecentCardFfi], in window: UIWindow, studio: Studio, after delay: Duration = .zero) {
        work?.cancel()
        let screen = window.bounds.size
        guard !PagePicture.isTooWide(screen) else { return }
        let look = studio.look(width: PagePicture.width(onScreen: screen.width))
        let stale = cards.filter { !pictures.isCurrent($0, look: look) && !failed.contains($0.id + $0.leaf.updatedAt) }
        guard !stale.isEmpty, let api = studio.store.api else { return }
        work = Task { [weak self] in
            // What brought the reader here finishes moving, and a leaf just
            // left finishes saving.
            try? await Task.sleep(for: delay)
            for card in stale {
                while self?.isHeld == true, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(120)) }
                // Turned meanwhile: whoever sees it turn asks again.
                guard !Task.isCancelled, let self, window.bounds.size == screen else { return }
                if let picture = await self.picture(of: card.id, api: api, in: window, studio: studio) {
                    guard !Task.isCancelled, window.bounds.size == screen else { return }
                    self.pictures.keep(picture, for: card, look: look)
                } else if !Task.isCancelled {
                    self.failed.insert(card.id + card.leaf.updatedAt)
                }
                try? await Task.sleep(for: .milliseconds(60))
            }
        }
    }

    public func stop() {
        work?.cancel()
        work = nil
    }

    func picture(of card: String, api: PinkhaApi, in window: UIWindow, studio: Studio) async -> PagePicture? {
        guard let page = await StillPage.read(card, api: api, defaults: studio.settings.defaultReaderSettings)
        else { return nil }
        let look = page.look(studio.settings, ambient: studio.ambient)
        let view = StillPage(page: page, look: look, api: api)
            .environment(studio.settings).environment(studio.store).environment(\.dynamicTypeSize, studio.textSize)
        let controller = UIHostingController(rootView: view)
        controller.overrideUserInterfaceStyle = look.isDark ? .dark : .light
        // The reading place is found again in this list, at this width.
        controller.view.frame = CGRect(
            x: 0, y: 0, width: PagePicture.width(onScreen: window.bounds.width), height: window.bounds.height)
        controller.view.isUserInteractionEnabled = false
        controller.view.accessibilityElementsHidden = true
        // Where the bar would be: the text runs over the same room.
        if page.cover == nil {
            controller.additionalSafeAreaInsets.top = ReadingPlaceRuler.barHeight
        }
        window.insertSubview(controller.view, at: 0)
        defer { controller.view.removeFromSuperview() }
        controller.view.layoutIfNeeded()

        guard let list = Self.list(in: controller.view) else { return nil }
        let ruler = ReadingPlaceRuler(list: list, blocks: page.blocks, hidden: page.hidden)
        // Rows find their height over a few frames, pictures are read.
        var still = 0, last = CGPoint.zero
        var frames = 0
        while frames < 30 {
            guard !Task.isCancelled else { return nil }
            // A diagram takes a second or two, and gives up by itself.
            if DiagramRenderer.shared.isDrawing { still = 0 } else { frames += 1 }
            if let place = page.place { UIView.performWithoutAnimation { _ = ruler.go(to: place) } }
            let now = CGPoint(x: list.contentOffset.y, y: list.contentSize.height)
            still = now == last ? still + 1 : 0
            last = now
            if still >= (page.holdsPictures ? 9 : 3), ruler.isLaidOut { break }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return .taken(
            of: list, ruler: ruler, paper: UIColor(look.paper), isCovered: page.cover != nil,
            followsAmbient: page.followsAmbient)
    }

    static func list(in view: UIView) -> UICollectionView? {
        if let list = view as? UICollectionView { return list }
        return view.subviews.lazy.compactMap(list).first
    }
}

// MARK: - The page

/// What a leaf's page is drawn from, read away from the main thread.
struct StillPageContent: Sendable {
    let id: String
    let title: String
    let cover: String?
    let icon: String?
    let isLocked: Bool
    let direction: String?
    let theme: String?
    let settings: LeafReaderSettings
    let blocks: [EditableBlock]
    let properties: LeafProperties?
    let place: ResolvedPlaceFfi?

    /// The rows of the callouts that open closed.
    var hidden: Set<String> { blocks.rowsHidden(by: blocks.foldedCallouts()) }

    var appearance: ReaderAppearance { ReaderAppearance.parse(settings.themeAppearance) }
    var followsAmbient: Bool { appearance == .ambient }
    /// Something in it is read from the disk after the page is up.
    var holdsPictures: Bool {
        cover != nil || blocks.contains(where: \.content.isReadLate)
    }

    @MainActor
    func look(_ settings: AppSettings, ambient: AmbientLight) -> StillPageLook {
        let device = UITraitCollection.deviceUserInterfaceStyle == .dark
        let app = switch settings.appearance {
        case .light, .parchment: false
        case .dark: true
        case .system: device
        }
        let dark = appearance.effectiveDark(
            systemIsDark: device, settingsIsDark: app, ambientIsDark: ambient.isDark)
        let theme = self.theme.flatMap(AppSettings.Theme.init(rawValue:)) ?? settings.theme
        return StillPageLook(
            theme: theme, isDark: theme.effectiveColorScheme(darkVariant: dark).map { $0 == .dark } ?? dark,
            paper: settings.paper(of: theme, darkVariant: dark) ?? Color.pinkhaSurface(dark: dark),
            ink: settings.ink(of: theme, darkVariant: dark),
            accent: settings.accentColor)
    }
}

extension BlockContentFfi {
    /// Read from the disk, or drawn elsewhere, once its row is up.
    fileprivate var isReadLate: Bool {
        switch self {
        case .text, .heading, .quote, .todo, .divider, .bulletedListItem, .numberedListItem, .table, .math: false
        case .code: isDiagram
        default: true
        }
    }
}

extension StillPageContent {
    /// Whether a row of the list is read late, from its place from the end:
    /// what comes before the blocks depends on the leaf.
    func lateRows(folded: Set<String>?) -> (_ row: Int, _ count: Int) -> Bool {
        let hidden = blocks.rowsHidden(by: folded ?? blocks.foldedCallouts())
        let late = blocks.filter { !hidden.contains($0.id) }.map(\.content.isReadLate)
        return { row, count in
            let block = row - (count - 1 - late.count)
            return late.indices.contains(block) ? late[block] : block < 0 && cover != nil
        }
    }
}

struct StillPageLook {
    let theme: AppSettings.Theme
    let isDark: Bool
    let paper: Color
    let ink: Color?
    let accent: Color
}

/// A leaf's list, built from the same rows as `LeafView.documentRows` and in
/// the same order, with nothing that can be touched.
struct StillPage: View {
    let page: StillPageContent
    let look: StillPageLook
    let api: PinkhaApi
    /// To be shown around: without the buttons of who writes it.
    var isWhole = false
    /// The callouts closed on screen, rather than those that open closed.
    var tappedFolds: Set<String>?

    static func read(_ card: String, api: PinkhaApi, defaults: LeafReaderSettings) async -> StillPageContent? {
        await Task.detached(priority: .utility) {
            guard let page = try? api.recentPage(cardId: card),
                  let leaf = try? JSONDecoder().decode(LeafFfi.self, from: Data(page.leafJson.utf8))
            else { return nil }
            return content(of: leaf, place: page.place, api: api, defaults: defaults)
        }.value
    }

    /// From its top, whether it has a card or not.
    static func readWhole(_ leafId: String, api: PinkhaApi, defaults: LeafReaderSettings) async -> StillPageContent? {
        await Task.detached(priority: .userInitiated) {
            (try? api.getLeaf(id: leafId)).map { content(of: $0, place: nil, api: api, defaults: defaults) }
        }.value
    }

    nonisolated private static func content(
        of leaf: LeafFfi, place: ResolvedPlaceFfi?, api: PinkhaApi, defaults: LeafReaderSettings
    ) -> StillPageContent {
        StillPageContent(
            id: leaf.id,
            title: leaf.title.map(\.content).joined(), cover: leaf.cover, icon: leaf.icon,
            isLocked: leaf.locked ?? false, direction: leaf.textDirection,
            theme: leaf.theme, settings: leaf.readerSettings ?? defaults,
            blocks: LeafViewModel.flattenBlocks(leaf.blocks, depth: 0),
            properties: try? LeafProperties.read(leafId: leaf.id, api: api), place: place)
    }

    var body: some View {
        let typography = ReaderTypographyOverrides(page.settings)
        let folded = tappedFolds ?? page.blocks.foldedCallouts()
        let hidden = page.blocks.rowsHidden(by: folded)
        List {
            LeafDecorView(
                cover: page.cover, icone: page.icon, recentEmojis: [], verrouille: page.isLocked || isWhole,
                onCouverture: { _ in }, onImageData: { _ in }, onImageFichier: { _ in }, onIcone: { _ in })
                .listRowBackground(Color.clear).listRowSeparator(.hidden).listRowInsets(EdgeInsets())

            LeafTitleView(
                title: .constant(page.title), focusDemande: .constant(false), focusCursorOffset: .constant(nil),
                onSave: {}, onNewBlock: { _ in }, themeForeground: look.ink.map(UIColor.init))
                .disabled(true)
                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 16, leading: 20, bottom: 8, trailing: 20))

            if let properties = page.properties, !properties.showsNothing {
                LeafPropertyRows(properties: properties, ink: look.ink, onOpen: {}, onOpenPublishDate: {})
                    .modifier(LeafPropertyRowsChrome())
            }

            ForEach(Array(page.blocks.enumerated()), id: \.element.id) { index, block in
                if !hidden.contains(block.id) {
                    LeafBlockRow(
                        block: .constant(block), autoFocusId: .constant(nil), autoFocusOffset: .constant(nil),
                        cb: callbacks(block, isFolded: folded.contains(block.id)),
                        ordinal: page.blocks.numberedListOrdinal(at: index),
                        bars: page.blocks.enclosingBars(at: index),
                        editable: !page.isLocked || block.content.isNavigationTarget || block.content.scrollsSideways,
                        interactive: false) { EmptyView() }
                }
            }
            .modifier(LeafBlockRowChrome(margin: typography.pageMargin))

            AddBlockButton {}
                .opacity(0)
                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 70, trailing: 20))
        }
        .modifier(LeafBlockListStyle())
        .ignoresSafeArea(.container, edges: page.cover == nil ? [] : .top)
        .modifier(ReaderRenderingEnvironment(
            theme: look.theme, fontScale: page.settings.fontScale, typography: typography))
        .tint(look.accent)
        .environment(\.leafPaper, look.paper)
        .environment(\.asksTheWeb, false)
        .environment(\.drawsWholePage, isWhole)
        .environment(\.colorScheme, look.isDark ? .dark : .light)
        .transaction { $0.animation = nil }
    }

    private func callbacks(_ block: EditableBlock, isFolded: Bool) -> BlockCallbacks {
        var callbacks = BlockCallbacks.inert
        callbacks.isReadOnly = page.isLocked
        callbacks.isFolded = isFolded
        callbacks.loadSection = { [api, leaf = page.id] in LeafSection.read($0, shownIn: leaf, api: api) }
        callbacks.accentColor = look.accent
        callbacks.themeForegroundColor = look.ink
        callbacks.effectiveTextDirection = block.textDirection ?? page.direction
        callbacks.resolveLinkedLeaf = { [api, leaf = page.id] in LinkedLeaf(id: $0, shownIn: leaf, api: api) }
        return callbacks
    }
}
