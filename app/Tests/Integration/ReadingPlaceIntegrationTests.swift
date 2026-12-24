import Testing
import Foundation
import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore
import PinkhaComposer
@testable import PinkhaRichText
@testable import LeafFeature

/// A leaf opened as the app opens it, in a real window, on a library and a
/// Recents file of its own.
@MainActor
final class LeafOnScreen {
    private(set) var api: PinkhaApi
    private(set) var store: PinkhaStore
    private(set) var recents = RecentsModel()
    let settings = AppSettings()
    let readerMode = ReaderMode()
    let ambient = AmbientLight()
    let pictures: CardPictures
    private var tabs = TabManager()
    private let folder: URL
    private(set) var window: UIWindow?
    private var textSize = UIContentSizeCategory.large

    init() throws {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("reading-place-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        api = try PinkhaApi(dbPath: folder.appendingPathComponent("library.db").path)
        try api.openRecents(path: folder.appendingPathComponent("recents.db").path)
        store = PinkhaStore(api: api)
        pictures = CardPictures(folder: folder.appendingPathComponent("pictures", isDirectory: true))
        recents.reload(from: api)
    }

    /// The same files, and nothing left in memory.
    func relaunch() throws {
        api = try PinkhaApi(dbPath: folder.appendingPathComponent("library.db").path)
        try api.openRecents(path: folder.appendingPathComponent("recents.db").path)
        store = PinkhaStore(api: api)
        recents = RecentsModel()
        recents.reload(from: api)
        tabs = TabManager()
    }

    func cleanUp() {
        window?.isHidden = true
        window = nil
        try? FileManager.default.removeItem(at: folder)
    }

    /// Paragraphs of one to eight lines, headings and dividers among them.
    func makeLeaf(blocks count: Int, title: String = "Long leaf") throws -> String {
        let leaf = try api.createLeaf(title: title)
        let sentence = "The page keeps the line where the eye left it, whatever the light. "
        for index in 0..<count {
            let content: BlockContentFfi = switch index % 9 {
            case 3: .heading(level: 2, text: [InlineTextFfi(content: "Part \(index)", styles: [])])
            case 6: .divider
            default: .text([InlineTextFfi(
                content: "Paragraph \(index). " + String(repeating: sentence, count: 1 + index % 5), styles: [])])
            }
            let json = String(decoding: try JSONEncoder().encode(content), as: UTF8.self)
            _ = try api.addBlock(leafId: leaf, blockContentJson: json)
        }
        return leaf
    }

    func open(_ leaf: String, width: CGFloat = 402, height: CGFloat = 874) {
        // What is kept in memory of a leaf must not stand in for the place.
        let root = NavigationStack { OpenedLeaf(leafId: leaf, api: api) }
            .environment(settings).environment(store).environment(recents)
            .environment(tabs).environment(Composer()).environment(readerMode)
            .environment(ambient).environment(pictures)
        show(AnyView(root), width: width, height: height)
    }

    private func show(_ root: AnyView, width: CGFloat, height: CGFloat) {
        // In the app's own scene: the status bar's room, a real bar.
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        let window = scene.map(UIWindow.init(windowScene:)) ?? UIWindow()
        window.frame = CGRect(x: 0, y: 0, width: width, height: height)
        window.rootViewController = UIHostingController(rootView: root)
        window.isHidden = false
        self.window = window
        apply(textSize)
        window.layoutIfNeeded()
    }

    /// A window with an empty screen, to draw pages under.
    func openNothing() { show(AnyView(Color.gray), width: 402, height: 874) }

    func close() async {
        window?.rootViewController?.beginAppearanceTransition(false, animated: false)
        window?.rootViewController?.endAppearanceTransition()
        window?.rootViewController = nil
        window?.isHidden = true
        window = nil
        await settle(0.1)
    }

    func apply(_ size: UIContentSizeCategory) {
        textSize = size
        window?.traitOverrides.preferredContentSizeCategory = size
    }

    func resize(to size: CGSize) {
        window?.frame = CGRect(origin: .zero, size: size)
        window?.layoutIfNeeded()
    }

    /// Suspends, rather than spinning the run loop: what the app leaves for
    /// the next turn of the main queue only runs then.
    func settle(_ seconds: TimeInterval = 1.2) async {
        try? await Task.sleep(for: .seconds(seconds))
    }

    var list: UICollectionView {
        get throws { try #require(window.flatMap { Self.find(UICollectionView.self, in: $0) }) }
    }

    /// Scrolls as a finger does, by steps, so that rows are measured and
    /// filled on the way.
    func scroll(to y: CGFloat) async throws {
        let list = try list
        var asked: CGFloat = 0
        while asked < y {
            asked += 500
            // From where it is: the bar's own adjustments move it too.
            list.contentOffset.y = min(y, list.contentOffset.y + 500)
            list.layoutIfNeeded()
            await settle(0.02)
        }
        await settle(0.3)
    }

    /// The paragraph under the bar, and how high it starts: the same height
    /// for the same paragraph is the same line in the same place.
    func topParagraph() throws -> (text: String, y: CGFloat) {
        let list = try list
        let line = max(list.adjustedContentInset.top, (window?.safeAreaInsets.top ?? 0) + 44)
        let texts = Self.all(ExpandingTextView.self, in: list)
            .filter { !Self.isHidden($0, below: list) }
            .map { (text: String($0.text.prefix(14)), frame: $0.convert($0.bounds, to: window)) }
            .filter { $0.frame.maxY > line && !$0.text.isEmpty }
            .sorted { $0.frame.minY < $1.frame.minY }
        let first = try #require(texts.first)
        return (first.text, first.frame.minY)
    }

    /// The list keeps the rows it no longer shows, hidden.
    static func isHidden(_ view: UIView, below list: UIView) -> Bool {
        sequence(first: view, next: { $0 === list ? nil : $0.superview }).contains { $0.isHidden || $0.alpha == 0 }
    }

    private static func find<V: UIView>(_ type: V.Type, in view: UIView) -> V? { all(type, in: view).first }
    private static func all<V: UIView>(_ type: V.Type, in view: UIView) -> [V] {
        ((view as? V).map { [$0] } ?? []) + view.subviews.flatMap { all(type, in: $0) }
    }
}

/// What each frame shows, as it is committed.
@MainActor
final class FrameWatch: NSObject {
    private(set) var tops: [(text: String, y: CGFloat)] = []
    private var link: CADisplayLink?
    private let screen: LeafOnScreen

    init(_ screen: LeafOnScreen) {
        self.screen = screen
        super.init()
        link = CADisplayLink(target: self, selector: #selector(tick))
        link?.add(to: .main, forMode: .common)
    }

    /// Runs ahead of the frame: what it reads is what the last one showed.
    @objc private func tick() {
        if let top = try? screen.topParagraph() { tops.append(top) }
    }

    func stop() -> [(text: String, y: CGFloat)] {
        link?.invalidate()
        return tops
    }
}

@MainActor
@Suite("Reading place — a leaf opens where it was left", .serialized)
struct ReadingPlaceIntegrationTests {
    /// Well under a line of body text.
    private static let sameLine: CGFloat = 2

    @Test(arguments: [900, 6_000, 20_000] as [CGFloat])
    func aLongLeafOpensOnTheSameLine(depth: CGFloat) async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 400)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: depth)
        let left = try screen.topParagraph()
        await screen.close()

        let frames = FrameWatch(screen)
        screen.open(leaf)
        await screen.settle()
        // Few frames are drawn in that time on a loaded machine.
        for _ in 0..<50 where frames.tops.count < 8 { await screen.settle(0.1) }
        let settled = try screen.topParagraph()
        // The first tick may precede the first frame.
        let shown = frames.stop().dropFirst()

        #expect(settled.text == left.text)
        #expect(abs(settled.y - left.y) < Self.sameLine, "\(left) → \(settled)")
        #expect(shown.count > 5)
        let strayed = shown.filter { $0.text != left.text || abs($0.y - left.y) > Self.sameLine }
        #expect(strayed.isEmpty, "\(strayed.count) of \(shown.count) frames were elsewhere: \(strayed.prefix(6))")
    }

    @Test func aBiggerTextKeepsTheLine() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 300)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 9_000)
        let left = try screen.topParagraph()
        await screen.close()

        screen.apply(.accessibilityLarge)
        screen.open(leaf)
        await screen.settle()
        let bigger = try screen.topParagraph()
        // The line begins at another word once the text is bigger: it is
        // the paragraph that must be the same.
        let read = try #require(screen.recents.current.cards.first)
        #expect(read.leaf.id == leaf)
        #expect(left.text == bigger.text, "\(left) → \(bigger)")
    }

    @Test func aLeafLeftAtTheTopOpensAtTheTop() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 60)
        screen.open(leaf)
        await screen.settle()
        let list = try screen.list
        #expect(abs(list.contentOffset.y + list.adjustedContentInset.top) < 1)
        await screen.close()
        screen.open(leaf)
        await screen.settle()
        let again = try screen.list
        #expect(abs(again.contentOffset.y + again.adjustedContentInset.top) < 1)
        #expect(screen.recents.current.cards.count == 1)
    }

    @Test func theLineIsStillThereAfterARelaunch() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 300)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 7_000)
        let left = try screen.topParagraph()
        await screen.close()

        try screen.relaunch()
        screen.open(leaf)
        await screen.settle()
        let again = try screen.topParagraph()
        #expect(again.text == left.text && abs(again.y - left.y) < Self.sameLine, "\(left) → \(again)")
    }

    @Test func turningTheDeviceKeepsTheParagraph() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 300)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 7_000)
        await screen.settle(0.6)
        let before = try screen.topParagraph()
        screen.resize(to: CGSize(width: 874, height: 402))
        await screen.settle()
        let turned = try screen.topParagraph()
        #expect(turned.text == before.text, "\(before) → \(turned)")
        screen.resize(to: CGSize(width: 402, height: 874))
        await screen.settle()
        let back = try screen.topParagraph()
        #expect(back.text == before.text, "\(before) → \(back)")
    }

    @Test func eachGroupHasItsOwnPlaceInTheSameLeaf() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 200)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 5_000)
        let main = try screen.topParagraph()
        await screen.close()

        screen.recents.addGroup(named: "Second")
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 1_500)
        let second = try screen.topParagraph()
        await screen.close()
        #expect(main.text != second.text)
        #expect(screen.recents.groups.map(\.cards.count) == [1, 1])

        let first = try #require(screen.recents.groups.first { $0.isMain })
        screen.recents.select(group: first.id)
        screen.open(leaf)
        await screen.settle()
        let again = try screen.topParagraph()
        #expect(again.text == main.text && abs(again.y - main.y) < Self.sameLine, "\(main) → \(again)")
    }

    /// A page turn takes the card along; coming back to the first leaf finds
    /// the place it was left at, and a curl given up leaves the card alone.
    @Test func thePlaceOfEachPageOfABookIsKept() throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let first = try screen.makeLeaf(blocks: 40, title: "One")
        let second = try screen.makeLeaf(blocks: 40, title: "Two")
        let leaf = try screen.api.getLeaf(id: first)
        let session = ReadingSession()
        session.attach(screen.recents)
        #expect(session.arrive(at: first, isGlimpsed: false) == nil)
        let place = ReadingPlaceFfi(
            block: BlockPlaceFfi(id: leaf.blocks[20].id, index: 20, character: 3, quote: "agraph", nearby: []),
            shift: 0.25)
        session.save(place, in: first)

        #expect(session.arrive(at: second, isGlimpsed: true) == nil)
        screen.recents.reload()
        #expect(screen.recents.current.cards.map(\.leaf.id) == [first])

        session.turned(to: second)
        screen.recents.reload()
        #expect(screen.recents.current.cards.map(\.leaf.id) == [second])

        let back = session.arrive(at: first, isGlimpsed: false)
        #expect(back?.blockId == leaf.blocks[20].id)
        #expect(back?.shift == 0.25)
    }

    @Test func fullTextAndBackDoesNotMoveTheText() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 200)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: 5_000)
        await screen.settle(0.4)
        let before = try screen.topParagraph()
        screen.readerMode.toggle()
        await screen.settle(0.8)
        screen.readerMode.toggle()
        await screen.settle(0.8)
        let after = try screen.topParagraph()
        #expect(after.text == before.text && abs(after.y - before.y) < Self.sameLine, "\(before) → \(after)")
    }

    // MARK: - The card's picture

    /// The picture is written in the background: read at once, it is there,
    /// and it is the last one kept.
    @Test func aPictureJustKeptIsReadBack() async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        screen.open(try screen.makeLeaf(blocks: 3))
        await screen.settle()
        await screen.close()
        let card = try #require(screen.recents.current.cards.first)
        let look = PageLook(settings: screen.settings, ambient: screen.ambient, width: 402, textSize: .large)
        func page(_ height: CGFloat) -> PagePicture {
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let size = CGSize(width: 1_200, height: height)
            let image = UIGraphicsImageRenderer(size: size, format: format).image { context in
                UIColor.brown.setFill()
                context.fill(CGRect(origin: .zero, size: size))
            }
            return PagePicture(image: image, headroom: 0, pageWidth: 402, followsAmbient: false)
        }
        // The larger one takes longer to write.
        screen.pictures.keep(page(6_000), for: card, look: look)
        screen.pictures.keep(page(600), for: card, look: look)
        let read = try #require(await screen.pictures.fullSize(card.id))
        #expect(read.image.size.height == 600)
    }

    /// Taken when the leaf goes, or drawn afterwards without opening it: the
    /// card shows the same page either way, on the same line.
    @Test(arguments: [0, 4_000] as [CGFloat])
    func theCardShowsThePageAsItWasLeft(depth: CGFloat) async throws {
        let screen = try LeafOnScreen()
        defer { screen.cleanUp() }
        let leaf = try screen.makeLeaf(blocks: 200)
        screen.open(leaf)
        await screen.settle()
        try await screen.scroll(to: depth)
        await screen.close()
        await screen.settle(0.8)

        let card = try #require(screen.recents.current.cards.first)
        let look = PageLook(settings: screen.settings, ambient: screen.ambient, width: 402, textSize: .large)
        #expect(screen.pictures.isCurrent(card, look: look))
        let taken = try #require(await screen.pictures.fullSize(card.id))

        screen.openNothing()
        let window = try #require(screen.window)
        let studio = PagePhotographer.Studio(
            settings: screen.settings, ambient: screen.ambient, store: screen.store, textSize: .large)
        let start = ContinuousClock.now
        let drawn = try #require(await PagePhotographer(pictures: screen.pictures)
            .picture(of: card.id, api: screen.api, in: window, studio: studio))
        print("PIC drawn in", ContinuousClock.now - start)
        Attachment.record(try #require(taken.image.pngData()), named: "taken-\(Int(depth)).png")
        Attachment.record(try #require(drawn.image.pngData()), named: "drawn-\(Int(depth)).png")
        #expect(abs(drawn.headroom - taken.headroom) < 1)
        let difference = try Self.difference(taken.image, drawn.image)
        #expect(difference < 0.01, "\(difference)")
    }

    /// The share of the pixels, on a coarse grid, that are not the same.
    static func difference(_ a: UIImage, _ b: UIImage) throws -> Double {
        func pixels(_ image: UIImage) throws -> [UInt8] {
            let width = 201, height = 437
            var bytes = [UInt8](repeating: 0, count: width * height)
            let context = try #require(CGContext(
                data: &bytes, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
                space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue))
            context.draw(try #require(image.cgImage), in: CGRect(x: 0, y: 0, width: width, height: height))
            return bytes
        }
        let left = try pixels(a), right = try pixels(b)
        #expect(Set(left).count > 8, "a page, not a blank")
        let changed = zip(left, right).count { abs(Int($0) - Int($1)) > 40 }
        return Double(changed) / Double(left.count)
    }
}
