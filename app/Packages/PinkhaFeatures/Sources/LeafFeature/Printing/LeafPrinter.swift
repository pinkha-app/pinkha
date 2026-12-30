import PDFKit
import PinkhaCore
import PinkhaFFI
import UIKit
import UniformTypeIdentifiers
import WebKit

/// A leaf as pages of a PDF. WebKit lays out the page Rust writes and cuts it
/// between blocks and lines; UIKit only draws what it cut.
@MainActor
final class LeafPrinter: NSObject {
    enum Failure: Error { case notLoaded, tooSlow }

    /// Margins of 14 mm.
    private static let margin: CGFloat = 40
    /// A page that never finishes loading must still give an answer.
    private static let patience: Duration = .seconds(20)

    private var loading: CheckedContinuation<Void, any Error>?

    static func pdf(leafId: String, api: PinkhaApi) async throws -> Data {
        let language = Bundle.main.preferredLocalizations.first ?? "en"
        let diagrams = PageDiagrams()
        let html = try await Task.detached(priority: .userInitiated) {
            try api.printablePage(leafId: leafId, language: language, diagrams: diagrams)
        }.value
        return try await LeafPrinter().print(html)
    }

    /// A4, or Letter where paper is measured in inches.
    static var paper: CGRect {
        Locale.current.measurementSystem == .us
            ? CGRect(x: 0, y: 0, width: 612, height: 792)
            : CGRect(x: 0, y: 0, width: 595, height: 842)
    }

    private func print(_ html: String) async throws -> Data {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.setURLSchemeHandler(LeafPictures(html: html), forURLScheme: LeafPictures.scheme)
        let paper = Self.paper
        let printable = paper.insetBy(dx: Self.margin, dy: Self.margin)
        let web = WKWebView(frame: CGRect(origin: .zero, size: printable.size), configuration: configuration)
        web.overrideUserInterfaceStyle = .light
        web.navigationDelegate = self
        let timeout = Task { [weak self] in
            try await Task.sleep(for: Self.patience)
            self?.finish(.failure(Failure.tooSlow))
        }
        defer { timeout.cancel() }
        try await withCheckedThrowingContinuation { continuation in
            loading = continuation
            web.load(URLRequest(url: LeafPictures.page))
        }

        let renderer = PageRenderer(paper: paper, printable: printable)
        renderer.addPrintFormatter(web.viewPrintFormatter(), startingAtPageAt: 0)
        let data = NSMutableData()
        UIGraphicsBeginPDFContextToData(data, paper, nil)
        renderer.prepare(forDrawingPages: NSRange(location: 0, length: renderer.numberOfPages))
        for page in 0..<renderer.numberOfPages {
            UIGraphicsBeginPDFPage()
            renderer.drawPage(at: page, in: paper)
        }
        UIGraphicsEndPDFContext()
        return data as Data
    }

    private func finish(_ result: Result<Void, any Error>) {
        loading?.resume(with: result)
        loading = nil
    }
}

extension LeafPrinter: WKNavigationDelegate {
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finish(.success(())) }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        finish(.failure(error))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
        finish(.failure(error))
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { finish(.failure(Failure.notLoaded)) }
}

/// `UIPrintPageRenderer` takes its sizes from a print job; there is none here.
private final class PageRenderer: UIPrintPageRenderer {
    private let paper: CGRect
    private let printable: CGRect

    init(paper: CGRect, printable: CGRect) {
        self.paper = paper
        self.printable = printable
    }

    override var paperRect: CGRect { paper }
    override var printableRect: CGRect { printable }
}

/// Answers the page and its pictures, each decoded at the size it is printed:
/// a leaf can hold more photos than memory can at full size.
private final class LeafPictures: NSObject, WKURLSchemeHandler {
    static let scheme = "pinkha-page"
    static let page = URL(string: "pinkha-page://leaf/")!
    /// 300 dots per inch across the text of an A4 page.
    nonisolated private static let longestSide: CGFloat = 2150

    private let html: Data
    private var stopped: Set<ObjectIdentifier> = []

    init(html: String) { self.html = Data(html.utf8) }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { return task.didFailWithError(URLError(.badURL)) }
        guard url.path.hasPrefix("/picture/") else {
            return answer(task, url: url, type: "text/html", data: html)
        }
        let file = String(url.path.dropFirst("/picture/".count))
        Task {
            let picture = await Self.picture(file)
            guard stopped.remove(ObjectIdentifier(task)) == nil else { return }
            guard let picture else { return task.didFailWithError(URLError(.fileDoesNotExist)) }
            answer(task, url: url, type: "image/jpeg", data: picture)
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) { stopped.insert(ObjectIdentifier(task)) }

    private func answer(_ task: any WKURLSchemeTask, url: URL, type: String, data: Data) {
        task.didReceive(URLResponse(url: url, mimeType: type, expectedContentLength: data.count,
                                    textEncodingName: type == "text/html" ? "utf-8" : nil))
        task.didReceive(data)
        task.didFinish()
    }

    @concurrent
    nonisolated private static func picture(_ file: String) async -> Data? {
        let picture = ImageStorage.thumbnail(for: file, maxPixelSize: longestSide)
            ?? cover(file).flatMap { UIImage(contentsOfFile: $0.path) }?
                .preparingThumbnail(of: CGSize(width: longestSide, height: longestSide))
        return picture.flatMap(onWhite)?.jpegData(compressionQuality: 0.85)
    }

    /// JPEG has no transparency: without paper under it, it would be black.
    nonisolated private static func onWhite(_ picture: UIImage) -> UIImage? {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: picture.size, format: format).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(origin: .zero, size: picture.size))
            picture.draw(at: .zero)
        }
    }

    nonisolated private static func cover(_ file: String) -> URL? {
        guard !file.contains("/") else { return nil }
        return try? CoverImageStorage.directory().appendingPathComponent(file)
    }
}
