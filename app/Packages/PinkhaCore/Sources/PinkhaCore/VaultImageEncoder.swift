import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Prepares a new picture (image block or cover) for a library that
/// Obsidian also reads, and that leaves the device: as a `.pinkha` file, and
/// soon as a public web page.
///
/// Two rules:
/// - **Format.** Obsidian displays only `obsidianReadable`
///   (obsidian.md/help/file-formats). Any other format ImageIO decodes (HEIC,
///   TIFF…) is re-encoded once, as JPEG — PNG when it has transparency.
/// - **No location, ever.** GPS and the textual location fields (city,
///   country…) are removed from every picture that carries them. A picture
///   Obsidian shows is rewritten **without recompression** when ImageIO can
///   (`CGImageDestinationCopyImageSource`: JPEG, TIFF, HEIC, PSD — Apple
///   QA1895, checked on device), otherwise re-encoded as PNG, whose pixels are
///   identical. When neither is possible the picture is refused, not kept.
///
/// Everything else is kept: pixel dimensions, orientation, colour profile,
/// other metadata. A picture without location keeps its exact bytes.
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

    public enum Failure: LocalizedError, Equatable {
        /// The picture carries a location that could not be removed.
        case locationNotRemovable

        public var errorDescription: String? {
            String(localized: "This picture says where it was taken, and that could not be removed, so it was not added.")
        }
    }

    public static func prepare(_ data: Data, fileExtension: String) throws -> Prepared {
        let declared = ImageStorage.sanitized(fileExtension)
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) > 0,
              let identifier = CGImageSourceGetType(source) as String?,
              let actual = UTType(identifier) else {
            // ImageIO cannot read it (SVG, a damaged file): kept as given,
            // never lost. Its metadata cannot be inspected either.
            return Prepared(data: data, fileExtension: declared)
        }
        let actualExtension = actual.preferredFilenameExtension.map(ImageStorage.sanitized)
        let prepared: Prepared?
        if let ext = actualExtension, obsidianReadable.contains(ext) {
            // The bytes decide the name: a PNG labelled `.jpg` is stored as `.png`.
            let kept = Prepared(data: data, fileExtension: ext == "jpeg" ? "jpg" : ext)
            guard ImageLocation.isPresent(in: source) else { return kept }
            prepared = rewrittenLosslessly(source, as: kept.fileExtension)
                ?? pixelIdenticalPNG(source)
        } else {
            prepared = reencoded(source)
        }
        guard let prepared else {
            if ImageLocation.isPresent(in: source) { throw Failure.locationNotRemovable }
            return Prepared(data: data, fileExtension: declared)
        }
        guard let check = CGImageSourceCreateWithData(prepared.data as CFData, nil),
              !ImageLocation.isPresent(in: check) else { throw Failure.locationNotRemovable }
        return prepared
    }

    /// Same format, same compressed pixels, new metadata. The call can
    /// succeed and still leave GPS behind (PNG keeps its `eXIf` chunk), so
    /// the result is checked before it is trusted.
    private static func rewrittenLosslessly(_ source: CGImageSource, as ext: String) -> Prepared? {
        guard let type = CGImageSourceGetType(source) else { return nil }
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(output, type, 1, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageDestinationMetadata: ImageLocation.metadataWithout(source),
            kCGImageMetadataShouldExcludeGPS: true,
        ]
        guard CGImageDestinationCopyImageSource(destination, source, options as CFDictionary, nil),
              let check = CGImageSourceCreateWithData(output, nil),
              !ImageLocation.isPresent(in: check) else { return nil }
        return Prepared(data: output as Data, fileExtension: ext)
    }

    /// The least lossy fallback for a picture Obsidian shows but ImageIO
    /// cannot rewrite in place (PNG with GPS, GIF, WebP, AVIF, BMP): PNG is
    /// lossless, so the decoded pixels are identical; the file grows for a
    /// lossy WebP or AVIF. Every frame of an animation is kept (APNG), with
    /// its delay; an animation keeps no metadata.
    private static func pixelIdenticalPNG(_ source: CGImageSource) -> Prepared? {
        let frames = CGImageSourceGetCount(source)
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, UTType.png.identifier as CFString, frames, nil) else { return nil }
        if frames == 1 {
            guard let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return nil }
            CGImageDestinationAddImageAndMetadata(destination, image, ImageLocation.metadataWithout(source), nil)
        } else {
            CGImageDestinationSetProperties(destination, [
                kCGImagePropertyPNGDictionary: [kCGImagePropertyAPNGLoopCount: loopCount(source)],
            ] as CFDictionary)
            for index in 0..<frames {
                guard let image = CGImageSourceCreateImageAtIndex(source, index, nil) else { return nil }
                let frame: [CFString: Any] = [
                    kCGImagePropertyPNGDictionary: [kCGImagePropertyAPNGDelayTime: delay(source, index)],
                ]
                CGImageDestinationAddImage(destination, image, frame as CFDictionary)
            }
        }
        guard CGImageDestinationFinalize(destination) else { return nil }
        return Prepared(data: output as Data, fileExtension: "png")
    }

    /// JPEG, or PNG when the picture has transparency — JPEG has no alpha
    /// channel, and a transparent HEIC would come out with a black background.
    /// Only the first frame of a sequence (HEICS) is kept.
    private static func reencoded(_ source: CGImageSource) -> Prepared? {
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let hasAlpha = properties?[kCGImagePropertyHasAlpha] as? Bool ?? false
        let target: UTType = hasAlpha ? .png : .jpeg
        let output = NSMutableData()
        guard let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
              let destination = CGImageDestinationCreateWithData(
                output, target.identifier as CFString, 1, nil) else { return nil }
        let options: [CFString: Any] = target == .jpeg
            ? [kCGImageDestinationLossyCompressionQuality: jpegQuality] : [:]
        // The decoded image is not rotated: orientation travels in the
        // metadata, with the colour profile in the image itself.
        CGImageDestinationAddImageAndMetadata(
            destination, image, ImageLocation.metadataWithout(source), options as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return Prepared(data: output as Data, fileExtension: target == .jpeg ? "jpg" : "png")
    }

    private static func delay(_ source: CGImageSource, _ index: Int) -> Double {
        let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any] ?? [:]
        for (container, keys) in [
            (kCGImagePropertyGIFDictionary, [kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime]),
            (kCGImagePropertyWebPDictionary, [kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime]),
            (kCGImagePropertyPNGDictionary, [kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime]),
        ] {
            guard let values = properties[container] as? [CFString: Any] else { continue }
            for key in keys { if let delay = values[key] as? Double, delay > 0 { return delay } }
        }
        return 0.1
    }

    private static func loopCount(_ source: CGImageSource) -> Int {
        let properties = CGImageSourceCopyProperties(source, nil) as? [CFString: Any] ?? [:]
        for (container, key) in [
            (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFLoopCount),
            (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPLoopCount),
            (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGLoopCount),
        ] {
            if let count = (properties[container] as? [CFString: Any])?[key] as? Int { return count }
        }
        return 0
    }
}

/// Where a picture says it was taken: EXIF GPS (and its XMP mirror), and the
/// IPTC/XMP location fields a photo editor writes. A camera's MakerNote or a
/// custom XMP namespace is out of reach (Apple says so for
/// `kCGImageMetadataShouldExcludeGPS`).
enum ImageLocation {
    private static let textualFields: [String: Set<String>] = [
        "photoshop": ["City", "State", "Country"],
        "Iptc4xmpCore": ["Location", "CountryCode"],
        "Iptc4xmpExt": ["LocationCreated", "LocationShown"],
    ]

    static func isLocation(prefix: String, name: String) -> Bool {
        (prefix == "exif" && name.hasPrefix("GPS")) || (textualFields[prefix]?.contains(name) ?? false)
    }

    static func isPresent(in source: CGImageSource) -> Bool {
        for index in 0..<CGImageSourceGetCount(source) {
            let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
            if properties?[kCGImagePropertyGPSDictionary] != nil { return true }
        }
        return locationTags(in: CGImageSourceCopyMetadataAtIndex(source, 0, nil)).isEmpty == false
    }

    /// The source's metadata minus its location, with the orientation
    /// written explicitly: some containers (AVIF, HEIC) keep it outside the
    /// EXIF block, and the decoded image is never rotated.
    static func metadataWithout(_ source: CGImageSource) -> CGMutableImageMetadata {
        let metadata = CGImageSourceCopyMetadataAtIndex(source, 0, nil)
            .flatMap(CGImageMetadataCreateMutableCopy) ?? CGImageMetadataCreateMutable()
        for path in locationTags(in: metadata) {
            CGImageMetadataRemoveTagWithPath(metadata, nil, path as CFString)
        }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        if let orientation = properties?[kCGImagePropertyOrientation] as? Int {
            CGImageMetadataSetValueMatchingImageProperty(
                metadata, kCGImagePropertyTIFFDictionary, kCGImagePropertyTIFFOrientation,
                orientation as CFNumber)
        }
        return metadata
    }

    private static func locationTags(in metadata: CGImageMetadata?) -> [String] {
        guard let metadata, let tags = CGImageMetadataCopyTags(metadata) as? [CGImageMetadataTag] else {
            return []
        }
        return tags.compactMap { tag in
            guard let prefix = CGImageMetadataTagCopyPrefix(tag) as String?,
                  let name = CGImageMetadataTagCopyName(tag) as String?,
                  isLocation(prefix: prefix, name: name) else { return nil }
            return "\(prefix):\(name)"
        }
    }
}
