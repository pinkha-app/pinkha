import SwiftUI
import UIKit
import PinkhaCore

// ── A diagram in the page ─────────────────────────────────────────────────────

/// The picture of a Mermaid source, on the paper of the leaf. A tap opens it
/// full screen. While its source is typed, the last one that could be drawn
/// stays, with what Mermaid says of the new one.
struct DiagramView: View {
    let source: String
    let ink: Color
    @Binding var isUnreadable: Bool
    @Environment(\.self) private var environment
    @Environment(\.leafPaper) private var paper
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.displayScale) private var displayScale
    @State private var shown: DiagramRenderer.Drawing?
    @State private var picture: UIImage?
    @State private var failure: DiagramRenderer.Failure?
    @State private var isFullScreen = false
    @State private var pageWidth: CGFloat = 0
    @Environment(\.drawsWholePage) private var drawsWholePage

    private struct Request: Equatable {
        let source: String
        let style: DiagramRenderer.Style
    }

    private var request: Request {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        return Request(source: source, style: .init(
            paper: paper.hex(in: environment), ink: ink.hex(in: environment), fontSize: size))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let shown, let picture {
                drawing(shown, picture)
            } else if failure == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 120)
            }
            if let failure { explanation(failure) }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pageWidth = $0 }
        .task(id: request) { await draw(request) }
        .fullScreenCover(isPresented: $isFullScreen) {
            if let shown { DiagramViewer(drawing: shown, paper: paper, ink: ink) { isFullScreen = false } }
        }
    }

    /// As large as its text asks for, down to nine tenths of it to fit the
    /// page. Beyond, it scrolls: letters shrunk further cannot be read.
    private func drawing(_ drawing: DiagramRenderer.Drawing, _ picture: UIImage) -> some View {
        let scale = pageWidth > 0 ? min(1, max(drawsWholePage ? 0 : 0.9, pageWidth / drawing.size.width)) : 1
        return ScrollView(.horizontal) {
            Button { isFullScreen = true } label: {
                Image(uiImage: picture).resizable()
                    .frame(width: drawing.size.width * scale, height: drawing.size.height * scale)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaRowPress)
            .accessibilityLabel(Text("Diagram: \(drawing.words)"))
            .accessibilityHint(Text("Opens full screen"))
            .accessibilityAddTraits(.isImage)
            .accessibilityIdentifier("diagram")
            .frame(minWidth: pageWidth)
        }
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
    }

    private func explanation(_ failure: DiagramRenderer.Failure) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label("This diagram cannot be drawn.", systemImage: "exclamationmark.triangle")
                .font(.pinkha(.body).weight(.semibold))
            if case .notUnderstood(let message) = failure {
                Text(verbatim: message).font(.pinkha(.callout).monospaced()).textSelection(.enabled)
            }
        }
        .foregroundStyle(ink)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("diagram-failure")
    }

    private func draw(_ request: Request) async {
        // Not at every key: what is being typed is seldom a diagram.
        if shown != nil || failure != nil, DiagramRenderer.shared.known(request.source, style: request.style) == nil {
            try? await Task.sleep(for: .milliseconds(500))
            if Task.isCancelled { return }
        }
        do {
            let drawing = try await DiagramRenderer.shared.drawing(of: request.source, style: request.style)
            guard !Task.isCancelled else { return }
            picture = drawing.image(scale: displayScale)
            shown = drawing
            failure = nil
        } catch {
            guard !Task.isCancelled else { return }
            failure = error as? DiagramRenderer.Failure ?? .unavailable
        }
        isUnreadable = failure != nil
    }
}

// ── Full screen ───────────────────────────────────────────────────────────────

/// The diagram alone, drawn again at each zoom: always sharp.
struct DiagramViewer: View {
    let drawing: DiagramRenderer.Drawing
    let paper: Color
    let ink: Color
    let onClose: () -> Void

    var body: some View {
        ZStack(alignment: .topTrailing) {
            paper.ignoresSafeArea()
            Zoomable(maximumZoom: 12) { DiagramSheetView(drawing: drawing) }
                .ignoresSafeArea()
                .accessibilityLabel(Text("Diagram: \(drawing.words)"))
                .accessibilityIdentifier("diagram-full-screen")
            Button(action: onClose) {
                Image(systemName: "xmark")
                    .font(.pinkha(.title3).weight(.bold))
                    .frame(width: 32, height: 32)
                    .padding(8)
            }
            .buttonStyle(.glass)
            .tint(ink)
            .padding()
            .accessibilityLabel("Close")
        }
    }
}

/// Fits the diagram in its bounds.
private final class DiagramSheetView: UIView {
    override class var layerClass: AnyClass { DiagramTiles.self }

    init(drawing: DiagramRenderer.Drawing) {
        super.init(frame: .zero)
        isOpaque = false
        backgroundColor = .clear
        guard let tiles = layer as? DiagramTiles else { return }
        tiles.drawing = drawing
        tiles.levelsOfDetail = 5
        tiles.levelsOfDetailBias = 4
        tiles.tileSize = CGSize(width: 1_024, height: 1_024)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code") }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.setNeedsDisplay()
    }
}

/// Core Animation asks for the tiles on threads of its own, at the scale of
/// the zoom.
private final class DiagramTiles: CATiledLayer {
    /// Set once, before the layer is shown.
    nonisolated(unsafe) var drawing: DiagramRenderer.Drawing?

    override class func fadeDuration() -> CFTimeInterval { 0 }

    override func draw(in context: CGContext) {
        guard let drawing, drawing.size.width > 0, drawing.size.height > 0 else { return }
        let margin: CGFloat = 16
        let scale = min((bounds.width - 2 * margin) / drawing.size.width,
                        (bounds.height - 2 * margin) / drawing.size.height)
        guard scale > 0 else { return }
        context.translateBy(x: (bounds.width - drawing.size.width * scale) / 2,
                            y: (bounds.height - drawing.size.height * scale) / 2)
        context.scaleBy(x: scale, y: scale)
        drawing.draw(in: context)
    }
}

// ── Colours ───────────────────────────────────────────────────────────────────

extension EnvironmentValues {
    /// What the leaf is written on: its theme's page.
    @Entry var leafPaper: Color = Color(uiColor: .systemBackground)
}

private extension Color {
    /// `#rrggbb`, as the page of the renderer takes it.
    func hex(in environment: EnvironmentValues) -> String {
        let color = resolve(in: environment)
        let bytes = [color.red, color.green, color.blue].map { Int((min(max($0, 0), 1) * 255).rounded()) }
        return "#" + bytes.map { String(format: "%02x", $0) }.joined()
    }
}
