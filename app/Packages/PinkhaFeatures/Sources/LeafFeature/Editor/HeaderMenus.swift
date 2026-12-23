import SwiftUI
import ImageIO
import PinkhaCore
import PinkhaDesignSystem

// The cover and icon menus of a leaf and of a book: one content for both.

/// Sources, recent pictures, built-in covers, removal.
public struct CoverMenuContent: View {
    private let cover: String?
    private let onPhotos: () -> Void
    private let onFiles: () -> Void
    private let onPick: (String?) -> Void
    private var recents = RecentCoverPreviews.shared

    public init(cover: String?, onPhotos: @escaping () -> Void, onFiles: @escaping () -> Void,
                onPick: @escaping (String?) -> Void) {
        self.cover = cover
        self.onPhotos = onPhotos
        self.onFiles = onFiles
        self.onPick = onPick
    }

    public var body: some View {
        CoverSourceButtons(onPhotos: onPhotos, onFiles: onFiles)
        if !recents.items.isEmpty {
            RecentsRow {
                ForEach(Array(recents.items.enumerated()), id: \.element.name) { index, item in
                    Button {
                        RecentCovers.remember(item.name)
                        onPick(item.name)
                    } label: {
                        Label { Text("Recent cover \(index + 1)") } icon: { Image(uiImage: item.preview) }
                    }
                }
            }
        }
        Section("Included") {
            ForEach(CoverPreset.all) { preset in
                Button { onPick(preset.id) } label: {
                    Label {
                        Text(preset.label)
                    } icon: {
                        Image(uiImage: CoverPreview.of(preset))
                    }
                }
            }
        }
        if cover != nil {
            Divider()
            Button(role: .destructive) { onPick(nil) } label: {
                Label("Remove cover", systemImage: "trash")
            }
            .tint(.red)
        }
    }
}

/// The picker, the recent icons as they are drawn, removal.
public struct IconMenuContent: View {
    private let icon: String?
    private let recents: [String]
    private let onAll: () -> Void
    private let onPick: (String?) -> Void

    public init(icon: String?, recents: [String], onAll: @escaping () -> Void,
                onPick: @escaping (String?) -> Void) {
        self.icon = icon
        self.recents = recents
        self.onAll = onAll
        self.onPick = onPick
    }

    public var body: some View {
        Button(action: onAll) { Label("All icons", systemImage: "face.smiling") }
            .tint(.primary)
        if !recents.isEmpty {
            RecentsRow {
                ForEach(recents.prefix(8), id: \.self) { recent in
                    Button { onPick(recent) } label: {
                        Label { Text(verbatim: IconPreview.spokenName(recent)) } icon: {
                            Image(uiImage: IconPreview.of(recent))
                        }
                    }
                }
            }
        }
        if icon != nil {
            Divider()
            Button(role: .destructive) { onPick(nil) } label: {
                Label("Remove icon", systemImage: "trash")
            }
            .tint(.red)
        }
    }
}

/// Recent pictures side by side. The row draws the pictures alone; VoiceOver
/// reads the names. A palette hides its section's title, hence the `Text`.
private struct RecentsRow<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Section {
            Text("Recents")
            ControlGroup { content }.controlGroupStyle(.palette)
        }
    }
}

// ── Previews ─────────────────────────────────────────────────────────────────

/// The recent covers with their pictures, ready before the menu opens: a menu
/// draws what it has at that moment and never waits.
@MainActor @Observable
public final class RecentCoverPreviews {
    public static let shared = RecentCoverPreviews()
    public struct Item: Sendable { let name: String; let preview: UIImage }
    public private(set) var items: [Item] = []

    public func refresh() async {
        let known = Dictionary(uniqueKeysWithValues: items.map { ($0.name, $0.preview) })
        items = await Task.detached(priority: .utility) {
            guard let directory = try? CoverImageStorage.directory() else { return [] }
            return RecentCovers.list(limit: 5, in: directory).compactMap { name in
                (known[name] ?? CoverPreview.of(file: directory.appendingPathComponent(name)))
                    .map { Item(name: name, preview: $0) }
            }
        }.value
    }
}

/// A cover at menu size, its colours kept: a menu tints a template image.
enum CoverPreview {
    /// Beside a name: as wide as a menu's icon column takes.
    private static let named = CGSize(width: 40, height: 28)
    /// On its own, in the row of recent pictures.
    /// Five fit with air between them.
    private static let alone = CGSize(width: 43, height: 30)
    private static let pixelScale: CGFloat = 3
    @MainActor private static var presets: [String: UIImage] = [:]

    @MainActor static func of(_ preset: CoverPreset) -> UIImage {
        if let cached = presets[preset.id] { return cached }
        // Painted large, then reduced: Nebula's stars have a fixed size.
        let artwork = ImageRenderer(content: CoverGradient(preset).frame(width: 200, height: 140))
        artwork.scale = 1
        guard let picture = artwork.uiImage else { return UIImage() }
        let image = fill(named, with: picture)
        presets[preset.id] = image
        return image
    }

    static func of(file: URL) -> UIImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 400,
        ]
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let thumbnail = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        return fill(alone, with: UIImage(cgImage: thumbnail))
    }

    private static func fill(_ size: CGSize, with picture: UIImage) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = pixelScale
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            let frame = CGRect(origin: .zero, size: size)
            UIBezierPath(roundedRect: frame, cornerRadius: 6).addClip()
            context.cgContext.interpolationQuality = .high
            let ratio = max(size.width / picture.size.width, size.height / picture.size.height)
            let drawn = CGSize(width: picture.size.width * ratio, height: picture.size.height * ratio)
            picture.draw(in: CGRect(x: (size.width - drawn.width) / 2, y: (size.height - drawn.height) / 2,
                                    width: drawn.width, height: drawn.height))
        }.withRenderingMode(.alwaysOriginal)
    }
}

/// An icon at menu size: an emoji as it is, a symbol in the text's colour.
@MainActor
enum IconPreview {
    static func of(_ icon: String) -> UIImage {
        switch IconKind.parse(icon) {
        case .symbol(let name):
            return BlockRowView.neutralIcon(IconKind.resolvedSymbolName(name))
        case .emoji(let emoji):
            let text = NSAttributedString(string: emoji, attributes: [.font: UIFont.systemFont(ofSize: 24)])
            return UIGraphicsImageRenderer(size: text.size()).image { _ in text.draw(at: .zero) }
                .withRenderingMode(.alwaysOriginal)
        case .none:
            return UIImage()
        }
    }

    static func spokenName(_ icon: String) -> String {
        if case .symbol(let name) = IconKind.parse(icon) {
            return name.replacingOccurrences(of: ".", with: " ")
        }
        return icon
    }
}
