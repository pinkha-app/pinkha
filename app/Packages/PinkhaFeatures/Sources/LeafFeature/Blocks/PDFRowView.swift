import PDFKit
import SwiftUI
import PinkhaCore
import PinkhaFFI

/// `![[file.pdf#page=3&height=400]]`: one page of the document in the leaf,
/// all of it full screen.
struct PDFRowView: View {
    let pdf: PDFFfi

    @Environment(\.displayScale) private var displayScale
    @Environment(\.colorScheme) private var colorScheme
    @AppStorage(PDFPaper.key) private var isDimmed = true
    @State private var preview: PDFPreview?
    @State private var isMissing = false
    @State private var isReading = false
    @State private var columnWidth: CGFloat = 0

    private static let defaultHeight: CGFloat = 320
    private var height: CGFloat { pdf.height.map { CGFloat($0) } ?? Self.defaultHeight }

    var body: some View {
        Button { isReading = preview != nil } label: {
            VStack(alignment: .leading, spacing: 10) {
                if let image = preview?.image {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFit()
                        .modifier(PDFPaper(isDark: isDimmed && colorScheme == .dark))
                        .clipShape(.rect(cornerRadius: 6, style: .continuous))
                        .frame(maxWidth: .infinity, maxHeight: height)
                }
                caption
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.pinkhaSurfaceElevated, in: .rect(cornerRadius: 12, style: .continuous))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .padding(.vertical, 4)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "PDF, \(pdf.title)"))
        .accessibilityValue(isMissing ? Text("File not found") : pageCount)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("pdf-block")
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { columnWidth = $0 }
        .task(id: LoadKey(pdf: pdf, width: columnWidth)) { await load() }
        .fullScreenCover(isPresented: $isReading) { PDFReader(pdf: pdf) }
    }

    private var caption: some View {
        HStack(spacing: 10) {
            Image(systemName: isMissing ? "questionmark.folder" : "doc.richtext")
                .font(.title3)
                .foregroundStyle(.primary)
            VStack(alignment: .leading, spacing: 2) {
                Text(pdf.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.leading)
                (isMissing ? Text("File not found") : pageCount)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var pageCount: Text {
        guard let preview else { return Text(verbatim: "PDF") }
        if preview.isLocked { return Text("Protected by a password") }
        return Text("Page \(preview.page) of \(preview.pageCount)")
    }

    private struct LoadKey: Hashable {
        let pdf: PDFFfi
        let width: CGFloat
    }

    private func load() async {
        guard columnWidth > 0 else { return }
        let (pdf, size) = (pdf, CGSize(width: columnWidth, height: height))
        let scale = displayScale
        let loaded = await Task.detached(priority: .userInitiated) {
            PDFPreview(of: pdf, fitting: size, scale: scale)
        }.value
        guard !Task.isCancelled else { return }
        preview = loaded
        isMissing = loaded == nil
    }
}

/// A page drawn once, and where it is in its document.
struct PDFPreview: Sendable {
    let image: UIImage?
    let page: Int
    let pageCount: Int
    let isLocked: Bool

    init?(of pdf: PDFFfi, fitting size: CGSize, scale: CGFloat) {
        guard let url = ImageStorage.url(for: pdf.file), let document = PDFDocument(url: url) else { return nil }
        isLocked = document.isLocked
        pageCount = document.pageCount
        page = min(max(pdf.page ?? 1, 1), max(document.pageCount, 1))
        image = document.isLocked ? nil : document.page(at: page - 1)?
            .thumbnail(of: CGSize(width: size.width * scale, height: size.height * scale), for: .cropBox)
    }
}

/// White paper is a lamp in the dark: the page is shown light on dark, its
/// hues kept, unless the reader asks for the paper as it is.
struct PDFPaper: ViewModifier {
    static let key = "pdfDarkPages"
    let isDark: Bool

    func body(content: Content) -> some View {
        if isDark {
            content.colorInvert().hueRotation(.degrees(180))
        } else {
            content
        }
    }
}

/// The whole document, with the search and the selection PDFKit gives.
struct PDFReader: View {
    let pdf: PDFFfi

    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var colorScheme
    @AppStorage(PDFPaper.key) private var isDimmed = true

    var body: some View {
        NavigationStack {
            PDFPages(file: pdf.file, page: pdf.page)
                .modifier(PDFPaper(isDark: isDimmed && colorScheme == .dark))
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(pdf.title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                    if colorScheme == .dark {
                        ToolbarItem(placement: .primaryAction) {
                            Toggle("Dark pages", systemImage: "moon", isOn: $isDimmed)
                        }
                    }
                    if let url = ImageStorage.url(for: pdf.file) {
                        ToolbarItem(placement: .primaryAction) { ShareLink(item: url) }
                    }
                }
        }
        .tint(.primary)
        .accessibilityIdentifier("pdf-reader")
    }
}

private struct PDFPages: UIViewRepresentable {
    let file: String
    let page: Int?

    func makeUIView(context: Context) -> PDFView {
        let view = PDFPagesView()
        view.pageToOpen = page
        view.autoScales = true
        view.backgroundColor = .clear
        view.isFindInteractionEnabled = true
        if let url = ImageStorage.url(for: file) { view.document = PDFDocument(url: url) }
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {}
}

/// `go(to:)` does nothing while the view has no size.
final class PDFPagesView: PDFView {
    var pageToOpen: Int?

    override func layoutSubviews() {
        super.layoutSubviews()
        guard !bounds.isEmpty, let page = pageToOpen, let target = document?.page(at: page - 1) else { return }
        pageToOpen = nil
        go(to: target)
    }
}
