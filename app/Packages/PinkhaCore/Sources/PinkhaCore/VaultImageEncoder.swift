import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Prepares a new picture for a library that Obsidian also reads.
///
/// Obsidian displays only the formats in `obsidianReadable`
/// (obsidian.md/help/file-formats); an iPhone photo is HEIC, which it shows
/// as a broken link. VAULT-FORMAT O6 and § 21 ask for JPEG instead, so a
/// picture in any other format ImageIO can decode is re-encoded once, when it
/// enters the library. Pictures already readable keep their exact bytes.
///
/// The re-encoding keeps pixel dimensions, orientation and colour profile,
/// and drops GPS: a leaf can leave the device as a `.pinkha` file or be
/// published, and should not tell where its photos were taken.
///
/// Decoding a 12 MP photo takes a few hundred milliseconds: never call this
/// on the main thread.
public enum VaultImageEncoder {
    /// Image extensions Obsidian renders (help page "Accepted file formats",
    /// checked 2026-12-16).
    public static let obsidianReadable: Set<String> = [
        "avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp",
    ]

    /// Close to the camera's own JPEGs: no visible loss, about half the size
    /// of quality 1.
    public static let jpegQuality: Double = 0.9

    public struct Prepared: Sendable, Equatable {
        public let data: Data
        public let fileExtension: String
    }

    public static func prepare(_ data: Data, fileExtension: String) -> Prepared {
        let declared = ImageStorage.sanitized(fileExtension)
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) > 0,
              let identifier = CGImageSourceGetType(source) as String?,
              let actual = UTType(identifier) else {
            // ImageIO cannot read it (SVG, a damaged file): kept as given,
            // never lost.
            return Prepared(data: data, fileExtension: declared)
        }
        if let ext = actual.preferredFilenameExtension.map(ImageStorage.sanitized),
           obsidianReadable.contains(ext) {
            // The bytes decide the name: a PNG labelled `.jpg` is stored as `.png`.
            return Prepared(data: data, fileExtension: ext == "jpeg" ? "jpg" : ext)
        }
        return reencoded(source) ?? Prepared(data: data, fileExtension: declared)
    }

    /// JPEG, or PNG when the picture has transparency — JPEG has no alpha
    /// channel, and a transparent HEIC would come out with a black background.
    private static func reencoded(_ source: CGImageSource) -> Prepared? {
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let hasAlpha = properties?[kCGImagePropertyHasAlpha] as? Bool ?? false
        let target: UTType = hasAlpha ? .png : .jpeg
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, target.identifier as CFString, 1, nil) else { return nil }
        // Inherited properties carry orientation and the colour profile
        // through; a null value removes one (CGImageDestinationAddImageFromSource).
        var overrides: [CFString: Any] = [kCGImagePropertyGPSDictionary: kCFNull as Any]
        if target == .jpeg {
            overrides[kCGImageDestinationLossyCompressionQuality] = jpegQuality
        }
        CGImageDestinationAddImageFromSource(destination, source, 0, overrides as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return Prepared(data: output as Data, fileExtension: target == .jpeg ? "jpg" : "png")
    }
}
