import PDFKit
import PinkhaCore
import PinkhaFFI
import PinkhaRichText
import SwiftUI
import UIKit

/// The whole leaf in a PDF, as it is on screen: its paper, its theme, its
/// rows. They are drawn under the app's screens, a band at a time, as a list
/// only holds the rows it shows.
///
/// What is written stays text: sharp at any size, searched and copied. The
/// bands only picture what is around it.
@MainActor
struct WholePage {
    /// A page of a PDF is no taller; a longer leaf goes on, cut between rows.
    static let tallestPage: CGFloat = 14_400
    /// Tall bands: fewer waits for the rows to settle.
    private static let bandHeight: CGFloat = 1_600
    /// What the bar leaves over the first line.
    private static let breath: CGFloat = 24
    /// Nobody waits that long in front of the editor.
    private static let patience: Duration = .seconds(25)

    private struct Band {
        let top: CGFloat
        let height: CGFloat
        let picture: CGImage
    }

    /// A text of the leaf, laid out as its row lays it out.
    private struct Words {
        let text: StillText
        /// The corner of its view, in the leaf.
        let origin: CGPoint
        /// What its row lets see of it.
        let visible: CGRect

        @MainActor
        func draw(in context: CGContext) {
            context.saveGState()
            context.clip(to: visible)
            text.draw(at: origin, in: context)
            context.restoreGState()
        }
    }

    let pdf: Data
    /// The height of each page.
    let heights: [CGFloat]
    let width: CGFloat

    static func drawn(
        of leafId: String, api: PinkhaApi, folded: Set<String>?, width: CGFloat, in window: UIWindow,
        studio: PagePhotographer.Studio
    ) async -> WholePage? {
        guard width > 0, let page = await StillPage.readWhole(
            leafId, api: api, defaults: studio.settings.defaultReaderSettings) else { return nil }
        let look = page.look(studio.settings, ambient: studio.ambient)
        let view = StillPage(page: page, look: look, api: api, isWhole: true, tappedFolds: folded)
            .environment(studio.settings).environment(studio.store).environment(\.dynamicTypeSize, studio.textSize)
        let controller = UIHostingController(rootView: view)
        controller.overrideUserInterfaceStyle = look.isDark ? .dark : .light
        controller.safeAreaRegions = []
        controller.view.frame = CGRect(x: 0, y: 0, width: width, height: bandHeight)
        controller.view.isUserInteractionEnabled = false
        controller.view.accessibilityElementsHidden = true
        window.insertSubview(controller.view, at: 0)
        defer { controller.view.removeFromSuperview() }
        controller.view.layoutIfNeeded()
        guard let list = PagePhotographer.list(in: controller.view) else { return nil }
        list.contentInsetAdjustmentBehavior = .never
        list.contentInset = .zero

        let paper = UIColor(look.paper)
        let deadline = ContinuousClock.now + patience
        var bands: [Band] = []
        var words: [Words] = []
        var cuts: [CGFloat] = []
        var height: CGFloat = 0
        var start: Place? = Place(row: 0, shift: 0)
        let isLate = page.lateRows(folded: folded)
        while let from = start {
            guard !Task.isCancelled, ContinuousClock.now < deadline else { return nil }
            await settle(list, at: from, isLate: isLate)
            guard let strip = strip(of: list, from: from) else { return nil }
            // From the list, whose rows move as it learns their height, to the leaf.
            let shift = height - strip.top
            let texts = texts(in: list, rows: strip.rows)
            // Once, in the band where it starts.
            // In the order they are read: it is the one they are copied in.
            words += texts.filter { from.shift == 0 || $0.row > from.row }
                .compactMap { Self.words(of: $0.view, in: list, movedBy: shift) }
                .sorted { ($0.origin.y.rounded(), $0.origin.x) < ($1.origin.y.rounded(), $1.origin.x) }
            texts.forEach { $0.view.isHidden = true }
            let band = band(of: list, from: strip.top, to: strip.bottom, at: height, paper: paper)
            texts.forEach { $0.view.isHidden = false }
            guard let band else { return nil }
            bands.append(band)
            cuts += strip.rows.compactMap { top(ofRow: $0, in: list) }.map { $0 + shift }.filter { $0 > height }
            height += strip.bottom - strip.top
            cuts.append(height)
            start = strip.next
        }

        let top = page.cover == nil ? breath : 0
        return written(bands, words: words, height: height, cuts: cuts, top: top, width: width, paper: paper, on: list)
    }

    // MARK: - A band of the list

    /// A list only guesses where the rows it has not shown are: a place in it
    /// is a row, and how far into it.
    private struct Place: Equatable {
        let row: Int
        let shift: CGFloat
    }

    private static func frame(ofRow row: Int, in list: UICollectionView) -> CGRect? {
        guard list.numberOfSections == 1, row < list.numberOfItems(inSection: 0) else { return nil }
        return list.layoutAttributesForItem(at: IndexPath(item: row, section: 0))?.frame
    }

    private static func top(ofRow row: Int, in list: UICollectionView) -> CGFloat? { frame(ofRow: row, in: list)?.minY }

    /// From `place` to the last row shown whole; or what is shown of a row
    /// taller than the screen.
    private static func strip(
        of list: UICollectionView, from place: Place
    ) -> (top: CGFloat, bottom: CGFloat, rows: ClosedRange<Int>, next: Place?)? {
        guard let first = frame(ofRow: place.row, in: list) else { return nil }
        let top = first.minY + place.shift, limit = list.contentOffset.y + list.bounds.height
        let count = list.numberOfItems(inSection: 0)
        guard first.maxY <= limit + 0.5 else {
            guard limit > top + 1 else { return nil }
            return (top, limit, place.row...place.row, Place(row: place.row, shift: limit - first.minY))
        }
        var last = place.row
        var bottom = first.maxY
        while let next = frame(ofRow: last + 1, in: list), next.maxY <= limit + 0.5 {
            last += 1
            bottom = next.maxY
        }
        return (top, bottom, place.row...last, last + 1 < count ? Place(row: last + 1, shift: 0) : nil)
    }

    /// Rows find their height over a few frames, pictures are read.
    private static func settle(_ list: UICollectionView, at place: Place, isLate: (_ row: Int, _ count: Int) -> Bool) async {
        // Only the rows with pictures need more than what it takes to lay out.
        var still = 0, frames = 0
        var last = CGPoint(x: -1, y: -1)
        while frames < 60 {
            if DiagramRenderer.shared.isDrawing { still = 0 } else { frames += 1 }
            UIView.performWithoutAnimation {
                let lowest = max(0, list.contentSize.height - list.bounds.height)
                let wanted = (top(ofRow: place.row, in: list) ?? 0) + place.shift
                list.contentOffset = CGPoint(x: 0, y: min(wanted, lowest))
                list.layoutIfNeeded()
            }
            let now = CGPoint(x: list.contentOffset.y, y: list.contentSize.height)
            still = now == last ? still + 1 : 0
            last = now
            let count = list.numberOfItems(inSection: 0)
            let waits = still > 0 && (strip(of: list, from: place)?.rows.contains { isLate($0, count) } ?? true)
            if still >= (waits ? 9 : 2) { return }
            try? await Task.sleep(for: .milliseconds(waits ? 20 : 4))
        }
    }

    private static func band(of list: UICollectionView, from top: CGFloat, to bottom: CGFloat, at place: CGFloat, paper: UIColor) -> Band? {
        let size = CGSize(width: list.bounds.width, height: bottom - top)
        let format = UIGraphicsImageRendererFormat()
        format.scale = list.traitCollection.displayScale
        format.opaque = true
        // As JPEG: a PDF keeps it as it is, a bitmap would weigh ten times more.
        let data = UIGraphicsImageRenderer(size: size, format: format).jpegData(withCompressionQuality: 0.92) { context in
            paper.resolvedColor(with: list.traitCollection).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            context.cgContext.translateBy(x: 0, y: -top)
            list.layer.render(in: context.cgContext)
        }
        guard let source = CGDataProvider(data: data as CFData), let picture = CGImage(
            jpegDataProviderSource: source, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return Band(top: place, height: size.height, picture: picture)
    }

    private static func texts(in list: UICollectionView, rows: ClosedRange<Int>) -> [(row: Int, view: UIView)] {
        func texts(in view: UIView) -> [UIView] {
            if view.isHidden { return [] }
            return view is UITextView || view is StillTextPlace ? [view] : view.subviews.flatMap(texts)
        }
        return rows.flatMap { row in
            (list.cellForItem(at: IndexPath(item: row, section: 0)).map(texts) ?? []).map { (row, $0) }
        }
    }

    private static func words(of view: UIView, in list: UICollectionView, movedBy shift: CGFloat) -> Words? {
        guard let text = (view as? StillTextPlace)?.text ?? (view as? UITextView).map(StillText.init(of:)), !text.isEmpty
        else { return nil }
        let frame = view.convert(view.bounds, to: list)
        // A view drawn for its picture may never have been measured at its last width.
        _ = text.height(width: view.bounds.width)
        var visible = frame
        var ancestor = view.superview
        while let current = ancestor, current !== list {
            if current.clipsToBounds { visible = visible.intersection(current.convert(current.bounds, to: list)) }
            ancestor = current.superview
        }
        guard !visible.isEmpty else { return nil }
        return Words(
            text: text, origin: CGPoint(x: frame.minX, y: frame.minY + shift),
            visible: visible.offsetBy(dx: 0, dy: shift))
    }

    // MARK: - The pages

    /// Where each page ends: at the last row that starts before the limit.
    static func pageEnds(height: CGFloat, cuts: [CGFloat], tallest: CGFloat = tallestPage) -> [CGFloat] {
        var ends: [CGFloat] = []
        var start: CGFloat = 0
        while height - start > tallest {
            let limit = start + tallest
            // A row taller than half a page is cut through.
            let end = cuts.filter { $0 > start + tallest / 2 && $0 <= limit }.max() ?? limit
            ends.append(end)
            start = end
        }
        return ends + [height]
    }

    private static func written(
        _ bands: [Band], words: [Words], height: CGFloat, cuts: [CGFloat], top: CGFloat, width: CGFloat, paper: UIColor,
        on list: UIView
    ) -> WholePage? {
        guard height > 0 else { return nil }
        let ends = pageEnds(height: height + top, cuts: cuts.map { $0 + top })
        let data = NSMutableData()
        var heights: [CGFloat] = []
        UIGraphicsBeginPDFContextToData(data, .zero, nil)
        var start: CGFloat = 0
        for end in ends {
            let bounds = CGRect(x: 0, y: 0, width: width, height: end - start)
            UIGraphicsBeginPDFPageWithInfo(bounds, nil)
            guard let context = UIGraphicsGetCurrentContext() else { break }
            paper.resolvedColor(with: list.traitCollection).setFill()
            context.fill(bounds.insetBy(dx: -1, dy: -1))
            context.translateBy(x: 0, y: top - start)
            for band in bands where band.top + top < end && band.top + band.height + top > start {
                UIImage(cgImage: band.picture).draw(
                    in: CGRect(x: 0, y: band.top, width: width, height: band.height))
            }
            for words in words where words.visible.minY + top < end && words.visible.maxY + top > start {
                words.draw(in: context)
            }
            heights.append(bounds.height)
            start = end
        }
        UIGraphicsEndPDFContext()
        return WholePage(pdf: data as Data, heights: heights, width: width)
    }

    // MARK: - Where the screen is

    /// The band of the page the screen shows, from the bottom left as PDF
    /// counts. `share`: how far down the leaf, from 0 to 1.
    func place(at share: CGFloat, screenHeight: CGFloat) -> (page: Int, area: CGRect) {
        var top = min(max(0, share), 1) * heights.reduce(0, +)
        for (page, height) in heights.enumerated() {
            guard top >= height, page < heights.count - 1 else {
                let shown = min(screenHeight, height)
                let start = min(top, height - shown)
                return (page, CGRect(x: 0, y: height - start - shown, width: width, height: shown))
            }
            top -= height
        }
        return (0, .zero)
    }
}
