import PDFKit
import PinkhaFFI
import SwiftUI
import UIKit

/// Tells the scene that this leaf is the one on screen (`ScreenshotPages`).
struct LeafScreenshotHost: UIViewControllerRepresentable {
    let vm: LeafViewModel
    let studio: PagePhotographer.Studio?

    func makeUIViewController(context: Context) -> LeafScreenshotController {
        let controller = LeafScreenshotController(vm: vm)
        controller.studio = studio
        return controller
    }
    func updateUIViewController(_ controller: LeafScreenshotController, context: Context) {
        controller.vm = vm
        controller.studio = studio
    }
}

@MainActor
final class LeafScreenshotController: UIViewController {
    var vm: LeafViewModel
    var studio: PagePhotographer.Studio?
    private weak var pages: ScreenshotPages?

    init(vm: LeafViewModel) {
        self.vm = vm
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func loadView() {
        view = UIView()
        view.isUserInteractionEnabled = false
        view.accessibilityElementsHidden = true
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard let scene = view.window?.windowScene else { return }
        let pages = ScreenshotPages.of(scene)
        pages.show(self) { [weak self] in
            guard let self else { throw CancellationError() }
            return try await answer()
        }
        self.pages = pages
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        pages?.hide(self)
    }

    private func answer() async throws -> ScreenshotPages.Answer {
        // Before the first wait: the reader goes on scrolling and writing.
        vm.flushAllBursts()
        if let page = await wholePage() { return page }
        // Paper rather than nothing.
        let top = wordsAtTheTop
        let screen = view.window?.bounds.size ?? .zero
        let pdf = try await LeafPrinter.pdf(leafId: vm.leafId, api: vm.api)
        let place = LeafPrinter.place(of: top.words, at: top.share, in: pdf, screen: screen)
        return ScreenshotPages.Answer(pdf: pdf, page: place?.page ?? 0, visible: place?.area ?? .zero)
    }

    private func wholePage() async -> ScreenshotPages.Answer? {
        guard let studio, let window = view.window, let list = nearestList, list.contentSize.height > 0 else { return nil }
        let share = (list.contentOffset.y + list.adjustedContentInset.top) / list.contentSize.height
        let page = await WholePage.drawn(
            of: vm.leafId, api: vm.api, folded: vm.foldedCallouts, width: list.bounds.width, in: window, studio: studio)
        return page.map {
            let place = $0.place(at: share, screenHeight: list.bounds.height)
            return ScreenshotPages.Answer(pdf: $0.pdf, page: place.page, visible: place.area)
        }
    }

    /// The first words under the bar, and how far down the leaf they are.
    /// No words at the top of the leaf.
    private var wordsAtTheTop: (words: String?, share: CGFloat) {
        guard let list = nearestList else { return (nil, 0) }
        let ruler = ReadingPlaceRuler(
            list: list, blocks: vm.blocks, hidden: vm.blocks.rowsHidden(by: vm.foldedCallouts))
        guard let block = ruler.place()?.block,
              let index = vm.blocks.firstIndex(where: { $0.id == block.id }) else { return (nil, 0) }
        // A picture has no words: those just under it say where it is.
        let words = block.quote.isEmpty
            ? vm.blocks[index...].lazy.map(\.plainText).first { !$0.isEmpty } : block.quote
        return (words, list.contentOffset.y / max(1, list.contentSize.height))
    }

    private var nearestList: UICollectionView? {
        func list(in view: UIView) -> UICollectionView? {
            (view as? UICollectionView) ?? view.subviews.lazy.compactMap(list).first
        }
        var ancestor = view.superview
        while let view = ancestor, view !== view.window {
            if let found = list(in: view) { return found }
            ancestor = view.superview
        }
        return nil
    }
}

extension LeafPrinter {
    /// Where the screen is in the pages: a band as wide as the page, from the
    /// line that holds `words`. `share` tells apart lines that read the same.
    static func place(of words: String?, at share: CGFloat, in pdf: Data, screen: CGSize) -> (page: Int, area: CGRect)? {
        guard let document = PDFDocument(data: pdf), document.pageCount > 0,
              let first = document.page(at: 0), screen.width > 0 else { return nil }
        let paper = first.bounds(for: .mediaBox)
        let height = min(paper.height, paper.width * screen.height / screen.width)
        func band(page: Int, top: CGFloat) -> (page: Int, area: CGRect) {
            let bottom = max(paper.minY, top - height)
            return (page, CGRect(x: paper.minX, y: bottom, width: paper.width, height: max(1, top - bottom)))
        }
        guard let words = words?.trimmingCharacters(in: .whitespacesAndNewlines), !words.isEmpty else {
            return band(page: 0, top: paper.maxY)
        }
        // A line of the screen is cut elsewhere on paper.
        for length in [32, 16, 8] {
            let found = document.findString(String(words.prefix(length)), withOptions: [])
                .compactMap { match -> (page: Int, top: CGFloat)? in
                    guard let page = match.pages.first else { return nil }
                    return (document.index(for: page), match.bounds(for: page).maxY)
                }
            let wanted = share * CGFloat(document.pageCount)
            let nearest = found.min { a, b in
                abs(CGFloat(a.page) + 1 - a.top / paper.height - wanted)
                    < abs(CGFloat(b.page) + 1 - b.top / paper.height - wanted)
            }
            if let nearest { return band(page: nearest.page, top: min(paper.maxY, nearest.top + 8)) }
        }
        return nil
    }
}
