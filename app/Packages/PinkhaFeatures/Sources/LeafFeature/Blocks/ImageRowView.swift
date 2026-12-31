import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore
import PinkhaRichText

// ── Image block ───────────────────────────────────────────────────────────────

/// A picture resized by dragging its trailing edge, with an optional caption
/// edited like any block's text (the caption is the block's spans). Tap opens
/// it full screen.
///
/// The caption takes no room until there is one, or one is asked for from the
/// block's menu: an empty "Add a caption…" field sat under every picture and
/// read as an unexplained margin.
struct ImageRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let file: String
    let width: ImageWidthFfi
    let cb: BlockCallbacks

    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography
    @Environment(\.displayScale) private var displayScale
    @Environment(\.isEnabled) private var isEnabled

    @State private var columnWidth: CGFloat = 0
    @State private var image: UIImage?
    @State private var missing = false
    @State private var missingState = MissingFileState.notFound
    @State private var downloadRequested = false
    @State private var showingViewer = false
    @State private var captionRequested = false
    /// The width under the finger while the handle is dragged.
    @State private var draggedWidth: ImageWidthFfi?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            picture
                .frame(maxWidth: .infinity, alignment: .leading)
            if captionRequested || !block.spans.isEmpty { caption }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { columnWidth = $0 }
        .task(id: LoadKey(file: file, pixels: decodedPixels,
                          arrivals: VaultAssets.arrivals.generation)) { await load() }
        .fetchesMissingFile(file, isMissing: missing && Self.webAddress(file) == nil,
                            requested: downloadRequested, state: $missingState)
        .onAppear(perform: showCaptionIfFocusIsComing)
        .onChange(of: autoFocusId) { showCaptionIfFocusIsComing() }
        .fullScreenCover(isPresented: $showingViewer) {
            ImageViewer(file: file) { showingViewer = false }
        }
    }

    // ── Picture ──────────────────────────────────────────────────────────

    private var sizing: ImageSizing? {
        ImageStorage.pixelSize(for: file).map {
            ImageSizing(picture: $0, screenHeight: ImageSizing.currentScreenHeight)
        }
    }

    private var decodedPixels: Int {
        Self.decodedPixels(for: sizing, column: columnWidth, scale: displayScale)
    }

    /// Longer side to decode at, in pixels: enough for the widest the picture
    /// can be shown, so that resizing never decodes again. The longer side of
    /// a portrait is its height: decoding it at the column's width gave a
    /// screenshot half the pixels it was drawn over, hence its blur.
    static func decodedPixels(for sizing: ImageSizing?, column: CGFloat, scale: CGFloat) -> Int {
        guard column > 0 else { return 0 }
        let widest = sizing?.size(of: .full, inColumn: column) ?? CGSize(width: column, height: 0)
        return Int((max(widest.width, widest.height) * scale).rounded(.up))
    }

    @ViewBuilder
    private var picture: some View {
        if let address = Self.webAddress(file) {
            webPicture(address)
        } else if let sizing, !missing {
            ImageFrame(sizing: sizing, width: draggedWidth ?? width) {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                        .contentShape(Rectangle())
                        .onTapGesture { showingViewer = true }
                        .accessibilityLabel(block.content.plainText.isEmpty
                                            ? Text("Image") : Text(block.content.plainText))
                        .accessibilityAddTraits(.isImage)
                        // Never spoken; lets a UI test see which file is shown.
                        .accessibilityIdentifier("image-block-\(file)")
                } else {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(Color(.secondarySystemFill))
                }
            }
            .overlay { if let draggedWidth { sizeBadge(draggedWidth) } }
            .overlay(alignment: .trailing) { if canResize { resizeHandle(sizing) } }
        } else {
            MissingFileLabel(state: missingState, notFound: "Image not found on this device",
                             notFoundIcon: "photo.badge.exclamationmark") { downloadRequested = true }
                .font(.pinkha(.footnote))
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, minHeight: 80)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemFill)))
        }
    }

    /// A picture on the web, as a Markdown note from elsewhere may hold. It is
    /// kept in memory only, never copied into the library.
    static func webAddress(_ file: String) -> URL? {
        guard let url = URL(string: file), let scheme = url.scheme?.lowercased(),
              scheme == "https" || scheme == "http" else { return nil }
        return url
    }

    private func webPicture(_ address: URL) -> some View {
        WebPicture(address: address) { phase in
            switch phase {
            case .shown(let picture):
                picture.resizable().scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .accessibilityLabel(block.content.plainText.isEmpty ? Text("Image") : Text(block.content.plainText))
            case .failed:
                Label("Picture not loaded: \(address.host() ?? file)", systemImage: "wifi.exclamationmark")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 80)
                    .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemFill)))
            case .withheld:
                Label(address.host() ?? file, systemImage: "photo")
                    .font(.pinkha(.body))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 80)
                    .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemFill)))
            case .waiting:
                ProgressView().frame(maxWidth: .infinity, minHeight: 80)
            }
        }
        .frame(width: columnWidth > 0 ? columnWidth * width.fraction : nil)
    }

    // ── Resizing ─────────────────────────────────────────────────────────

    private var canResize: Bool { isEnabled && cb.onConvertContent != nil && image != nil }

    private func resizeHandle(_ sizing: ImageSizing) -> some View {
        ImageResizeHandle(
            onDrag: { drag(by: $0, sizing) },
            onEnd: { commitDrag() },
            onCancel: { draggedWidth = nil })
            .frame(width: 44)
            .frame(maxHeight: 120)
            .overlay {
                // The label colour ringed with the page's own: seen on a
                // light picture as well as on a dark one, in both schemes.
                Capsule()
                    .fill(Color(.label))
                    .stroke(Color(.systemBackground), lineWidth: 2)
                    .frame(width: 8)
                    .frame(maxHeight: 56)
                    .padding(.vertical, 6)
                    .allowsHitTesting(false)
            }
            .accessibilityElement()
            .accessibilityIdentifier("image-resize-handle")
            .accessibilityLabel(Text("Image size"))
            .accessibilityValue(Text(sizing.shownFraction(of: width, inColumn: columnWidth),
                                     format: .percent.precision(.fractionLength(0))))
            .accessibilityAdjustableAction { direction in
                let step = columnWidth / 10 * (direction == .increment ? 1 : -1)
                commit(sizing.width(from: width, draggedBy: step, inColumn: columnWidth))
            }
    }

    private func sizeBadge(_ width: ImageWidthFfi) -> some View {
        Text(sizing?.shownFraction(of: width, inColumn: columnWidth) ?? width.fraction,
             format: .percent.precision(.fractionLength(0)))
            .font(.pinkha(.title2).weight(.semibold).monospacedDigit())
            .foregroundStyle(.primary)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(.thickMaterial, in: Capsule())
            .fixedSize()
            .accessibilityHidden(true)
    }

    private func drag(by distance: CGFloat, _ sizing: ImageSizing) {
        let dragged = sizing.width(from: width, draggedBy: distance, inColumn: columnWidth)
        if let draggedWidth, dragged != draggedWidth, ImageWidthFfi.steps.contains(dragged) { Haptic.tap() }
        draggedWidth = dragged
    }

    private func commitDrag() {
        if let draggedWidth { commit(draggedWidth) }
        draggedWidth = nil
    }

    private func commit(_ newWidth: ImageWidthFfi) {
        guard newWidth != width else { return }
        cb.onConvertContent?(.image(file: file, caption: block.spans, width: newWidth))
    }

    // ── Caption ──────────────────────────────────────────────────────────

    /// "Add a caption", an arrow key or an undo aims the caret here: the
    /// field must exist to take it.
    private func showCaptionIfFocusIsComing() {
        if autoFocusId == block.id { captionRequested = true }
    }

    private var caption: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .footnote).pointSize * fontScale
        return BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                               placeholder: String(localized: "Add a caption…"),
                               baseFont: typography.resolvedFont(theme: theme, size: size),
                               extraAttrs: nil,
                               // `# ` in a caption would turn the image
                               // into a heading, and lose the picture.
                               convertible: false,
                               cb: cb,
                               onFocusChange: { focused in if !focused { captionRequested = false } })
            .foregroundStyle(.secondary)
    }

    private func load() async {
        let pixels = CGFloat(decodedPixels)
        guard pixels > 0 else { return }
        let file = self.file
        let loaded = await Task.detached(priority: .userInitiated) {
            ImageStorage.thumbnail(for: file, maxPixelSize: pixels)
        }.value
        guard !Task.isCancelled else { return }
        image = loaded
        missing = loaded == nil
    }

    private struct LoadKey: Equatable {
        let file: String
        let pixels: Int
        /// Files reached the device (#659): a missing one may be there now.
        let arrivals: Int
    }
}

extension ImageWidthFfi {
    var label: LocalizedStringKey {
        switch self {
        case .small:  return "Small"
        case .medium: return "Medium"
        case .full:   return "Full width"
        case .free:   return "Custom"
        }
    }

    var systemImage: String {
        switch self {
        case .small:         return "rectangle.split.3x1"
        case .medium:        return "rectangle.split.2x1"
        case .full, .free:   return "rectangle"
        }
    }
}

// ── Full-screen viewer ────────────────────────────────────────────────────────

/// The original image, on black.
struct ImageViewer: View {
    let file: String
    let onClose: () -> Void
    @State private var image: UIImage?

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Color.black.ignoresSafeArea()
            if let image {
                Zoomable(maximumZoom: 5) {
                    let view = UIImageView(image: image)
                    view.contentMode = .scaleAspectFit
                    view.accessibilityIgnoresInvertColors = true
                    return view
                }
                .ignoresSafeArea()
            } else {
                ProgressView().tint(.white)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Button(action: onClose) {
                Image(systemName: "xmark")
                    .font(.pinkha(.body).weight(.semibold))
                    .padding(12)
            }
            .buttonStyle(.glass)
            .padding()
            .accessibilityLabel("Close")
        }
        .task {
            let file = self.file
            image = await Task.detached(priority: .userInitiated) {
                // Bounded so a panorama does not decode to hundreds of MB.
                ImageStorage.thumbnail(for: file, maxPixelSize: 4096)
            }.value
        }
    }
}
