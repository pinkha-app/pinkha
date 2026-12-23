import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore
import PinkhaRichText

// ── Image block ───────────────────────────────────────────────────────────────

/// A picture at one of three widths, with an optional caption edited like any
/// block's text (the caption is the block's spans). Tap opens it full screen.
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

    @State private var columnWidth: CGFloat = 0
    @State private var image: UIImage?
    @State private var missing = false
    @State private var showingViewer = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            picture
                .frame(width: imageWidth > 0 ? imageWidth : nil, alignment: .leading)
                .frame(maxWidth: .infinity, alignment: .leading)
            caption
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { columnWidth = $0 }
        .task(id: LoadKey(file: file, pixels: Int(imageWidth * displayScale))) { await load() }
        .fullScreenCover(isPresented: $showingViewer) {
            ImageViewer(file: file) { showingViewer = false }
        }
    }

    private var imageWidth: CGFloat { columnWidth * width.fraction }

    @ViewBuilder
    private var picture: some View {
        if let image {
            Image(uiImage: image)
                .resizable()
                .scaledToFit()
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .contentShape(Rectangle())
                .onTapGesture { showingViewer = true }
                .contextMenu { widthMenu }
                .accessibilityLabel(block.content.plainText.isEmpty
                                    ? Text("Image") : Text(block.content.plainText))
                .accessibilityAddTraits(.isImage)
                // Never spoken; lets a UI test see which file is shown.
                .accessibilityIdentifier("image-block-\(file)")
        } else if missing {
            Label("Image not found on this device", systemImage: "photo.badge.exclamationmark")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, minHeight: 80)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemFill)))
                .contextMenu { widthMenu }
        } else {
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Color(.secondarySystemFill))
                .aspectRatio(4.0 / 3.0, contentMode: .fit)
        }
    }

    private var caption: some View {
        let size = UIFont.preferredFont(forTextStyle: .footnote).pointSize * fontScale
        return BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                               placeholder: String(localized: "Add a caption…"),
                               baseFont: typography.resolvedFont(theme: theme, size: size),
                               extraAttrs: nil,
                               // `# ` in a caption would turn the image
                               // into a heading, and lose the picture.
                               convertible: false,
                               cb: cb)
            .foregroundStyle(.secondary)
    }

    @ViewBuilder
    private var widthMenu: some View {
        ForEach(ImageWidthFfi.allCases, id: \.self) { option in
            Button {
                cb.onConvertContent?(.image(file: file, caption: block.spans, width: option))
            } label: {
                Label(option.label, systemImage: option == width ? "checkmark" : option.systemImage)
            }
            .tint(.primary)
        }
    }

    private func load() async {
        guard imageWidth > 0 else { return }
        let pixels = imageWidth * displayScale
        let file = self.file
        let loaded = await Task.detached(priority: .userInitiated) {
            ImageStorage.thumbnail(for: file, maxPixelSize: pixels)
        }.value
        image = loaded
        missing = loaded == nil
    }

    private struct LoadKey: Equatable {
        let file: String
        let pixels: Int
    }
}

extension ImageWidthFfi {
    var label: LocalizedStringKey {
        switch self {
        case .small:  return "Small"
        case .medium: return "Medium"
        case .full:   return "Full width"
        }
    }

    var systemImage: String {
        switch self {
        case .small:  return "rectangle.split.3x1"
        case .medium: return "rectangle.split.2x1"
        case .full:   return "rectangle"
        }
    }
}

// ── Full-screen viewer ────────────────────────────────────────────────────────

/// The original image, pinch- and double-tap-zoomable. UIScrollView does the
/// zoom: SwiftUI's MagnifyGesture has no bounded, bouncing zoom of its own.
struct ImageViewer: View {
    let file: String
    let onClose: () -> Void
    @State private var image: UIImage?

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Color.black.ignoresSafeArea()
            if let image {
                ZoomableImage(image: image).ignoresSafeArea()
            } else {
                ProgressView().tint(.white)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Button(action: onClose) {
                Image(systemName: "xmark")
                    .font(.body.weight(.semibold))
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

private struct ZoomableImage: UIViewRepresentable {
    let image: UIImage

    func makeUIView(context: Context) -> UIScrollView {
        let scroll = UIScrollView()
        scroll.backgroundColor = .clear
        scroll.minimumZoomScale = 1
        scroll.maximumZoomScale = 5
        scroll.showsHorizontalScrollIndicator = false
        scroll.showsVerticalScrollIndicator = false
        scroll.delegate = context.coordinator
        let view = UIImageView(image: image)
        view.contentMode = .scaleAspectFit
        view.isUserInteractionEnabled = true
        view.accessibilityIgnoresInvertColors = true
        scroll.addSubview(view)
        context.coordinator.imageView = view
        let doubleTap = UITapGestureRecognizer(target: context.coordinator,
                                               action: #selector(Coordinator.doubleTapped(_:)))
        doubleTap.numberOfTapsRequired = 2
        scroll.addGestureRecognizer(doubleTap)
        return scroll
    }

    func updateUIView(_ scroll: UIScrollView, context: Context) {
        context.coordinator.imageView?.frame = scroll.bounds
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator: NSObject, UIScrollViewDelegate {
        weak var imageView: UIImageView?

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }

        @objc func doubleTapped(_ recognizer: UITapGestureRecognizer) {
            guard let scroll = recognizer.view as? UIScrollView else { return }
            if scroll.zoomScale > 1 {
                scroll.setZoomScale(1, animated: true)
            } else {
                let point = recognizer.location(in: imageView)
                let size = CGSize(width: scroll.bounds.width / 2.5, height: scroll.bounds.height / 2.5)
                scroll.zoom(to: CGRect(origin: CGPoint(x: point.x - size.width / 2,
                                                       y: point.y - size.height / 2),
                                       size: size), animated: true)
            }
        }
    }
}
