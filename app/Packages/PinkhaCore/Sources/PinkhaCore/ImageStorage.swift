import Foundation
import ImageIO
import PinkhaFFI
import UIKit
import UniformTypeIdentifiers

/// The pictures of image blocks, kept as files next to the database —
/// `Application Support/Pinkha/Images/<uuid>.<ext>`. The leaf only stores
/// the file name; the bytes never enter its JSON (the rule covers follow).
///
/// Pictures are kept at full resolution: the author chose that over lighter
/// backups. Before `save`, `VaultImageEncoder` re-encodes what Obsidian cannot
/// show (HEIC → JPEG) and removes any location; a picture Obsidian shows and
/// that has none keeps its bytes. Files written before #489 may be HEIC.
/// Display goes through `thumbnail`, which decodes at screen size — a 12 MP
/// photo decoded whole is ~48 MB of memory.
public enum ImageStorage {
    public static func directory() throws -> URL {
        let base = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask,
            appropriateFor: nil, create: true)
        let dir = base.appendingPathComponent("Pinkha/Images", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// Where the device keeps `file`. A picture named by a path of the
    /// vault (`Folder/photo.png`, from Obsidian) is kept flat under its
    /// device name, chosen by Rust so two folders never collide (#659).
    public static func url(for file: String) -> URL? {
        let local = file.contains("/") ? assetDeviceName(file: file) : file
        guard isValidName(local) else { return nil }
        return try? directory().appendingPathComponent(local)
    }

    /// Writes the bytes as given under a fresh name and returns that name.
    @discardableResult
    public static func save(_ data: Data, fileExtension: String) throws -> String {
        let name = UUID().uuidString.lowercased() + "." + sanitized(fileExtension)
        let target = try directory().appendingPathComponent(name)
        try data.write(to: target, options: .atomic)
        VaultAssets.share(name, at: target)
        return name
    }

    /// Copies a PDF beside the pictures and returns its new name, which keeps
    /// the one it came with.
    public static func savePDF(from source: URL) throws -> String {
        let name = freshPdfName(original: source.lastPathComponent)
        let target = try directory().appendingPathComponent(name)
        try FileManager.default.copyItem(at: source, to: target)
        VaultAssets.share(name, at: target)
        return name
    }

    /// The image decoded so its longer side is at most `maxPixelSize`.
    public static func thumbnail(for file: String, maxPixelSize: CGFloat) -> UIImage? {
        guard let url = url(for: file),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: max(1, maxPixelSize),
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
            return nil
        }
        return UIImage(cgImage: cg)
    }

    /// The picture's size in pixels, the right way up, read from the file's
    /// header alone. `nil` when the file is missing or not a picture.
    @MainActor
    public static func pixelSize(for file: String) -> CGSize? {
        if let known = knownSizes[file] { return known }
        guard let url = url(for: file),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? CGFloat,
              let height = properties[kCGImagePropertyPixelHeight] as? CGFloat,
              width > 0, height > 0 else { return nil }
        // EXIF orientations 5 to 8 lie on their side.
        let orientation = properties[kCGImagePropertyOrientation] as? Int ?? 1
        let size = orientation >= 5 ? CGSize(width: height, height: width) : CGSize(width: width, height: height)
        knownSizes[file] = size
        return size
    }

    /// A file never changes under its name (`<uuid>.<ext>`), so neither does
    /// its size.
    @MainActor private static var knownSizes: [String: CGSize] = [:]

    /// The extension to keep for bytes of a given type ("heic", "png"…).
    public static func fileExtension(for type: UTType?) -> String {
        sanitized(type?.preferredFilenameExtension ?? "jpg")
    }

    /// A name this storage wrote: no path, no traversal.
    static func isValidName(_ file: String) -> Bool {
        !file.isEmpty && !file.contains("/") && !file.contains("\\") && !file.hasPrefix(".")
    }

    static func sanitized(_ ext: String) -> String {
        let lower = ext.lowercased()
        let ok = (1...5).contains(lower.count) && lower.allSatisfy { $0.isLetter || $0.isNumber }
        return ok ? lower : "jpg"
    }
}
