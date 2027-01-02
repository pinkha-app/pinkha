import ImageIO
import PinkhaCore
import PinkhaFFI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A leaf's page, photographed where its reader was.
public struct PagePicture: Sendable {
    public let image: UIImage
    /// How much of the top is only the room under the bar, in points of the
    /// page: a card starts below it, the opened page shows it.
    public let headroom: CGFloat
    /// The page's width when it was photographed.
    public let pageWidth: CGFloat
    /// The leaf follows the light of the room: another light, another page.
    let followsAmbient: Bool
}

/// Everything besides the leaf that changes how its page looks. A picture
/// taken under another one is out of date.
public struct PageLook: Equatable, Sendable {
    let isDark: Bool
    let isParchment: Bool
    /// The room's light, for the leaves that follow it.
    let ambientIsDark: Bool
    let width: Int
    let textSize: String
    let rendering: String

    @MainActor
    public init(settings: AppSettings, ambient: AmbientLight, width: CGFloat, textSize: DynamicTypeSize) {
        let device = UITraitCollection.deviceUserInterfaceStyle == .dark
        isDark = switch settings.appearance {
        case .light, .parchment: false
        case .dark: true
        case .system: device
        }
        isParchment = settings.appearance == .parchment
        ambientIsDark = ambient.isDark
        self.width = Int(width)
        self.textSize = "\(textSize)"
        let defaults = (try? JSONEncoder.sorted.encode(settings.defaultReaderSettings))
            .map { String(decoding: $0, as: UTF8.self) } ?? ""
        rendering = settings.theme.rawValue + defaults
    }

    var name: String { "\(isDark)|\(isParchment)|\(width)|\(textSize)|\(rendering)" }
}

private extension JSONEncoder {
    static let sorted: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return encoder
    }()
}

/// The pictures the cards of Recents show: one per card, kept on disk among
/// the caches, decoded away from the main thread and small in memory.
///
/// A picture is taken from the screen when a leaf is left — it is then
/// exactly what the reader saw, and what opening the card shows again. When
/// there is none, or the leaf, its place or the look changed since,
/// `PagePhotographer` draws the page off screen; the old picture stays until
/// the new one is there.
@MainActor
@Observable
public final class CardPictures {
    /// What a picture was taken of.
    struct Tag: Codable, Equatable, Sendable {
        var leaf: String
        var updatedAt: String
        var place: String
        var look: String
        /// Set for a leaf that follows the light of the room.
        var ambientIsDark: Bool?
        var headroom: Double
        var pageWidth: Double

        func shows(_ card: RecentCardFfi, look: PageLook) -> Bool {
            leaf == card.leaf.id && updatedAt == card.leaf.updatedAt && place == card.placeStamp
                && self.look == look.name && (ambientIsDark ?? look.ambientIsDark) == look.ambientIsDark
        }
    }

    /// Bumped when a card gets another picture: what the card draws again on.
    private var versions: [String: Int] = [:]
    @ObservationIgnored private var tags: [String: Tag] = [:]
    @ObservationIgnored private var thumbnails = NSCache<NSString, UIImage>()
    @ObservationIgnored private let folder: URL
    @ObservationIgnored private var saving: Task<Void, Never>?
    /// A card's last write: read after it, and written after the one before.
    @ObservationIgnored private var writing: [String: Task<Void, Never>] = [:]

    /// Wider than a card on any screen at its scale, an eighth of the page's
    /// own pixels.
    private static let thumbnailWidth: CGFloat = 560
    private static let memory = 48 * 1024 * 1024

    public init(folder: URL? = nil) {
        self.folder = folder ?? URL.cachesDirectory.appending(path: "RecentCards", directoryHint: .isDirectory)
        thumbnails.totalCostLimit = Self.memory
        try? FileManager.default.createDirectory(at: self.folder, withIntermediateDirectories: true)
        if let data = try? Data(contentsOf: index), let read = try? JSONDecoder().decode([String: Tag].self, from: data) {
            tags = read
        }
    }

    private var index: URL { folder.appending(path: "index.json") }
    private func file(_ card: String) -> URL { folder.appending(path: "\(card).jpg") }

    // MARK: - Reading

    public func version(of card: String) -> Int { versions[card] ?? 0 }

    public func isCurrent(_ card: RecentCardFfi, look: PageLook) -> Bool {
        tags[card.id]?.shows(card, look: look) ?? false
    }

    /// The card's picture if it is in memory: drawn with the card at once.
    public func ready(_ card: String) -> PagePicture? {
        guard let tag = tags[card], let image = thumbnails.object(forKey: card as NSString) else { return nil }
        return PagePicture(image: image, headroom: tag.headroom, pageWidth: tag.pageWidth, followsAmbient: tag.ambientIsDark != nil)
    }

    /// The card's picture, read from the disk if it must be.
    public func load(_ card: String) async -> PagePicture? {
        if let ready = ready(card) { return ready }
        guard let tag = tags[card] else { return nil }
        await writing[card]?.value
        guard let image = await Self.decode(file(card), width: Self.thumbnailWidth) else { return nil }
        if tags[card] == tag { remember(image, for: card) }
        return PagePicture(image: image, headroom: tag.headroom, pageWidth: tag.pageWidth, followsAmbient: tag.ambientIsDark != nil)
    }

    /// The same picture at the size it was taken, for the card that opens.
    public func fullSize(_ card: String) async -> PagePicture? {
        guard let tag = tags[card] else { return nil }
        await writing[card]?.value
        guard let image = await Self.decode(file(card), width: nil) else { return nil }
        return PagePicture(image: image, headroom: tag.headroom, pageWidth: tag.pageWidth, followsAmbient: tag.ambientIsDark != nil)
    }

    private nonisolated static func decode(_ file: URL, width: CGFloat?) async -> UIImage? {
        await Task.detached(priority: .userInitiated) {
            guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
                  let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                  let pixelsWide = properties[kCGImagePropertyPixelWidth] as? CGFloat,
                  let pixelsHigh = properties[kCGImagePropertyPixelHeight] as? CGFloat
            else { return nil }
            let scale = width.map { min(1, $0 / pixelsWide) } ?? 1
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceThumbnailMaxPixelSize: max(pixelsWide, pixelsHigh) * scale,
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map(UIImage.init(cgImage:))
        }.value
    }

    private func remember(_ image: UIImage, for card: String) {
        let pixels = image.cgImage.map { $0.bytesPerRow * $0.height } ?? 0
        thumbnails.setObject(image, forKey: card as NSString, cost: pixels)
    }

    // MARK: - Writing

    public func keep(_ picture: PagePicture, for card: RecentCardFfi, look: PageLook) {
        let id = card.id
        label(picture, for: card, look: look)
        // Shown at once from the picture itself, small.
        remember(Self.thumbnail(of: picture.image), for: id)
        versions[id, default: 0] += 1
        let file = file(id), image = picture.image, previous = writing[id]
        writing[id] = Task.detached(priority: .utility) {
            await previous?.value
            guard let data = image.jpegData(compressionQuality: 0.82) else { return }
            try? data.write(to: file, options: .atomic)
        }
    }

    /// The picture is of `card` as it is now. Said again once a leaf that was
    /// left has finished saving: its last words, its lock are on the picture
    /// already.
    func label(_ picture: PagePicture, for card: RecentCardFfi, look: PageLook) {
        tags[card.id] = Tag(
            leaf: card.leaf.id, updatedAt: card.leaf.updatedAt, place: card.placeStamp, look: look.name,
            ambientIsDark: picture.followsAmbient ? look.ambientIsDark : nil,
            headroom: picture.headroom, pageWidth: picture.pageWidth)
        saveIndex()
    }

    /// Forgets the pictures of cards that are gone.
    public func keepOnly(_ cards: Set<String>) {
        let gone = tags.keys.filter { !cards.contains($0) }
        guard !gone.isEmpty else { return }
        let writes = gone.compactMap { writing[$0] }
        for card in gone {
            writing[card] = nil
            tags[card] = nil
            versions[card] = nil
            thumbnails.removeObject(forKey: card as NSString)
        }
        let files = gone.map(file)
        Task.detached(priority: .utility) {
            for write in writes { await write.value }
            files.forEach { try? FileManager.default.removeItem(at: $0) }
        }
        saveIndex()
    }

    private static func thumbnail(of image: UIImage) -> UIImage {
        let pixels = image.size.width * image.scale
        guard pixels > thumbnailWidth else { return image }
        let ratio = thumbnailWidth / image.size.width
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let size = CGSize(width: thumbnailWidth, height: (image.size.height * ratio).rounded())
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
    }

    private func saveIndex() {
        saving?.cancel()
        saving = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled, let self else { return }
            let tags = self.tags, index = self.index
            Task.detached(priority: .utility) {
                if let data = try? JSONEncoder().encode(tags) { try? data.write(to: index, options: .atomic) }
            }
        }
    }
}
