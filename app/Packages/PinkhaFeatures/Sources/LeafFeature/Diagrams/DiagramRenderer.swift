import UIKit
import WebKit
import PinkhaFFI

// ── Diagrams ──────────────────────────────────────────────────────────────────

/// Draws Mermaid diagrams on the device, with the library that ships in the app.
///
/// One web view for all of them, never shown: it turns a source into a PDF,
/// sharp at any size. Its page has no network and no script of its own, so a
/// diagram received from someone can run nothing (`Self.page`); the library
/// comes in as a user script, which that policy does not stop.
@MainActor
public final class DiagramRenderer: NSObject {
    public static let shared = DiagramRenderer()

    public struct Style: Hashable, Sendable {
        /// `#rrggbb`: what the diagram is laid on, and its lines and letters.
        public var paper: String
        public var ink: String
        public var fontSize: Double

        public init(paper: String, ink: String, fontSize: Double) {
            self.paper = paper
            self.ink = ink
            self.fontSize = fontSize
        }
    }

    public struct Drawing: @unchecked Sendable {
        /// Read by several threads at once, never written.
        let page: CGPDFPage
        public let size: CGSize
        /// What is written in it, for VoiceOver.
        public let words: String

        /// At most `maxPixels` on its longer side.
        public func image(scale: CGFloat, maxPixels: CGFloat = 4_096) -> UIImage {
            let format = UIGraphicsImageRendererFormat()
            format.scale = min(scale, maxPixels / max(size.width, size.height, 1))
            format.opaque = false
            return UIGraphicsImageRenderer(size: size, format: format).image { draw(in: $0.cgContext) }
        }

        func draw(in context: CGContext) {
            context.saveGState()
            context.translateBy(x: 0, y: size.height)
            context.scaleBy(x: 1, y: -1)
            context.drawPDFPage(page)
            context.restoreGState()
        }
    }

    public enum Failure: Error, Equatable {
        /// What Mermaid says of the source.
        case notUnderstood(String)
        case unavailable
    }

    private struct Key: Hashable {
        let source: String
        let style: Style
    }

    /// What `diagram.js` returns.
    private struct Report: Sendable {
        let error: String?
        let size: CGSize
        let words: String
        let title: String

        init(_ answer: [String: Any]) {
            error = answer["error"] as? String
            size = CGSize(width: answer["width"] as? Double ?? 0, height: answer["height"] as? Double ?? 0)
            words = (answer["words"] as? [String] ?? []).joined(separator: ", ")
            title = answer["title"] as? String ?? ""
        }
    }

    private static let page = """
        <!doctype html><meta charset="utf-8">\
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:">\
        <style>html,body{margin:0}svg{display:block}</style><div id="stage"></div>
        """
    private static let patience: Duration = .seconds(15)
    private static let idleTime: Duration = .seconds(30)
    private static let mostKept = 40

    private var webView: WKWebView?
    private var loading: CheckedContinuation<Void, any Error>?
    private var lastWork: Task<Void, Never>?
    private var idle: Task<Void, Never>?
    private var drawings: [Key: Drawing] = [:]
    private var order: [Key] = []
    private var asked = 0

    /// One at a time, in the order asked.
    public func drawing(of source: String, style: Style) async throws -> Drawing {
        let key = Key(source: source, style: style)
        if let known = drawings[key] { return known }
        asked += 1
        defer { asked -= 1 }
        let previous = lastWork
        let work = Task { () throws -> Drawing in
            await previous?.value
            try Task.checkCancellation()
            if let known = drawings[key] { return known }
            let drawing = try await drawPatiently(key)
            keep(drawing, for: key)
            return drawing
        }
        lastWork = Task { _ = try? await work.value }
        return try await withTaskCancellationHandler { try await work.value } onCancel: { work.cancel() }
    }

    /// A diagram is being drawn, or waits for its turn.
    var isDrawing: Bool { asked > 0 }

    public func known(_ source: String, style: Style) -> Drawing? {
        drawings[Key(source: source, style: style)]
    }

    private func keep(_ drawing: Drawing, for key: Key) {
        drawings[key] = drawing
        order.append(key)
        if order.count > Self.mostKept { drawings[order.removeFirst()] = nil }
    }

    /// The first diagram waits for WebKit to start as well: on a busy device
    /// that alone can take longer than a diagram is given.
    private func drawPatiently(_ key: Key) async throws -> Drawing {
        let isStarting = webView == nil
        do { return try await draw(key) } catch Failure.unavailable where isStarting && !Task.isCancelled {
            return try await draw(key)
        }
    }

    private func draw(_ key: Key) async throws -> Drawing {
        idle?.cancel()
        defer { closeWhenIdle() }
        do {
            let web = try await readyWebView()
            let arguments: [String: Any] = [
                "source": key.source, "paper": key.style.paper, "ink": key.style.ink, "fontSize": key.style.fontSize,
            ]
            let report: Report = try await patiently { done in
                web.callAsyncJavaScript(Self.script, arguments: ["args": arguments], in: nil, in: .page) { result in
                    done(result.map { Report($0 as? [String: Any] ?? [:]) })
                }
            }
            if let message = report.error {
                // Where it stopped, without the names of the tokens it awaited.
                let place = message.components(separatedBy: "\nExpecting ")[0]
                throw Failure.notUnderstood(place)
            }
            let size = report.size
            guard size.width > 0, size.height > 0 else { throw Failure.unavailable }
            let configuration = WKPDFConfiguration()
            configuration.rect = CGRect(origin: .zero, size: size)
            configuration.allowTransparentBackground = true
            let data: Data = try await patiently { web.createPDF(configuration: configuration, completionHandler: $0) }
            guard let provider = CGDataProvider(data: data as CFData),
                  let page = CGPDFDocument(provider)?.page(at: 1) else { throw Failure.unavailable }
            return Drawing(page: page, size: size, words: report.title.isEmpty ? report.words : report.title)
        } catch let failure as Failure {
            // A view that did not answer is not asked again.
            if failure == .unavailable { webView = nil }
            throw failure
        }
    }

    /// The answer of the web view, or a failure when it takes too long: a
    /// source can keep a script busy for ever.
    private func patiently<Answer: Sendable>(
        _ ask: (@escaping @MainActor (Result<Answer, any Error>) -> Void) -> Void
    ) async throws -> Answer {
        let answer = OnlyAnswer<Answer>()
        let watch = Task {
            try? await Task.sleep(for: Self.patience)
            if !Task.isCancelled { answer.take(.failure(Failure.unavailable)) }
        }
        defer { watch.cancel() }
        return try await withCheckedThrowingContinuation { continuation in
            answer.continuation = continuation
            ask { result in answer.take(result.mapError { _ in Failure.unavailable }) }
        }
    }

    @MainActor
    private final class OnlyAnswer<Answer: Sendable> {
        var continuation: CheckedContinuation<Answer, any Error>?

        func take(_ result: Result<Answer, any Error>) {
            continuation?.resume(with: result)
            continuation = nil
        }
    }

    /// For the test that no diagram runs anything.
    func pageMark(_ name: String) async throws -> String? {
        try await webView?.callAsyncJavaScript(
            "return document.body.dataset[name] ?? null", arguments: ["name": name], contentWorld: .page) as? String
    }

    // ── The web view ──────────────────────────────────────────────────────────

    private func readyWebView() async throws -> WKWebView {
        if let webView { return webView }
        guard let library = await Self.library.value else { throw Failure.unavailable }
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.addUserScript(
            WKUserScript(source: library, injectionTime: .atDocumentEnd, forMainFrameOnly: true))
        let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600), configuration: configuration)
        web.navigationDelegate = self
        webView = web
        try await withCheckedThrowingContinuation { continuation in
            loading = continuation
            web.loadHTMLString(Self.page, baseURL: nil)
        }
        return web
    }

    private func finishLoading(_ result: Result<Void, any Error>) {
        loading?.resume(with: result)
        loading = nil
    }

    /// The web view is a process of its own: it goes when nothing is drawn.
    private func closeWhenIdle() {
        idle = Task { [weak self] in
            try? await Task.sleep(for: Self.idleTime)
            if !Task.isCancelled { self?.webView = nil }
        }
    }

    private static let script = resource("diagram", "js").map { String(decoding: $0, as: UTF8.self) } ?? ""

    /// Mermaid 12.4.1 (MIT), `dist/mermaid.min.js` as published, compressed:
    /// 1.3 MB in the app instead of 5.8. `DiagramTests` checks it against
    /// the digest of the published file.
    static let library = Task.detached(priority: .userInitiated) { () -> String? in
        guard let packed = resource("mermaid.min.js", "xz"),
              let source = try? (packed as NSData).decompressed(using: .lzma) else { return nil }
        return String(decoding: source as Data, as: UTF8.self)
    }

    /// Shipped by the app target (`app/Resources/Diagrams`), not by this
    /// package: Xcode tracks the app's files one by one, but can keep an old
    /// copy of a package's bundle, without the files added since.
    nonisolated private static func resource(_ name: String, _ type: String) -> Data? {
        Bundle.main.url(forResource: name, withExtension: type).flatMap { try? Data(contentsOf: $0) }
    }
}

extension DiagramRenderer: WKNavigationDelegate {
    /// The page itself, and nothing else: a link in a diagram leads nowhere.
    public func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        loading != nil && action.navigationType == .other ? .allow : .cancel
    }

    public func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finishLoading(.success(())) }

    public func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        finishLoading(.failure(Failure.unavailable))
    }

    public func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
        finishLoading(.failure(Failure.unavailable))
    }

    public func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        finishLoading(.failure(Failure.unavailable))
        self.webView = nil
    }
}
