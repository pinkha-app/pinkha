import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Pictures generated here with ImageIO, so the tests need no fixture and
/// say exactly what they put in. Shared by the unit and integration targets
/// (`Tests/Shared` in `project.yml`).
enum TestPicture {
    static let width = 64
    static let height = 32

    /// Where a photo editor says the picture was taken, without GPS.
    static let cityOnly: [CFString: Any] = [
        kCGImagePropertyIPTCDictionary: [kCGImagePropertyIPTCCity: "Lisbon",
                                         kCGImagePropertyIPTCKeywords: ["sea"]] as [CFString: Any],
    ]

    /// A Display P3 gradient in `type`, with the given orientation and, when
    /// asked, a GPS position and a city (Lisbon). Each frame is a different
    /// shade, so frames cannot be confused.
    static func make(_ type: UTType, orientation: Int = 1, gps: Bool = false,
                     city: Bool = false, alpha: Bool = false, frames: Int = 1) -> Data? {
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, type.identifier as CFString, frames, nil) else { return nil }
        var properties: [CFString: Any] = [kCGImagePropertyOrientation: orientation]
        if gps {
            properties[kCGImagePropertyGPSDictionary] = [
                kCGImagePropertyGPSLatitude: 38.72, kCGImagePropertyGPSLatitudeRef: "N",
                kCGImagePropertyGPSLongitude: 9.14, kCGImagePropertyGPSLongitudeRef: "W",
            ] as [CFString: Any]
        }
        if city { properties.merge(cityOnly) { $1 } }
        for frame in 0..<frames {
            guard let image = gradient(alpha: alpha, shade: Double(frame) * 0.2) else { return nil }
            var frameProperties = properties
            if frames > 1 {
                frameProperties[kCGImagePropertyGIFDictionary] = [kCGImagePropertyGIFDelayTime: 0.25]
            }
            CGImageDestinationAddImage(destination, image, frameProperties as CFDictionary)
        }
        return CGImageDestinationFinalize(destination) ? output as Data : nil
    }

    private static func gradient(alpha: Bool, shade: Double) -> CGImage? {
        guard let space = CGColorSpace(name: CGColorSpace.displayP3),
              let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: space,
                bitmapInfo: (alpha ? CGImageAlphaInfo.premultipliedLast : .noneSkipLast).rawValue)
        else { return nil }
        for x in 0..<width {
            context.setFillColor(red: Double(x) / Double(width), green: 0.3 + shade, blue: 0.1,
                                 alpha: alpha ? 0.5 : 1)
            context.fill(CGRect(x: x, y: 0, width: 1, height: height))
        }
        return context.makeImage()
    }

    static func source(_ data: Data) -> CGImageSource? {
        CGImageSourceCreateWithData(data as CFData, nil)
    }

    static func properties(of data: Data, frame: Int = 0) -> [CFString: Any] {
        guard let source = source(data) else { return [:] }
        return CGImageSourceCopyPropertiesAtIndex(source, frame, nil) as? [CFString: Any] ?? [:]
    }

    static func type(of data: Data) -> String? {
        source(data).flatMap { CGImageSourceGetType($0) as String? }
    }

    static func frameCount(of data: Data) -> Int {
        source(data).map(CGImageSourceGetCount) ?? 0
    }

    /// Every metadata tag, as `prefix:name` — EXIF and XMP alike.
    static func tagNames(of data: Data) -> [String] {
        guard let source = source(data),
              let metadata = CGImageSourceCopyMetadataAtIndex(source, 0, nil),
              let tags = CGImageMetadataCopyTags(metadata) as? [CGImageMetadataTag] else { return [] }
        return tags.map { tag in
            let prefix = CGImageMetadataTagCopyPrefix(tag) as String? ?? ""
            let name = CGImageMetadataTagCopyName(tag) as String? ?? ""
            return "\(prefix):\(name)"
        }
    }

    /// Written independently of `ImageLocation`, so the tests do not check
    /// the encoder with its own definition: a GPS block in any frame, or a
    /// GPS or city/country tag in the metadata.
    static func hasLocation(_ data: Data) -> Bool {
        guard let source = source(data) else { return false }
        for frame in 0..<CGImageSourceGetCount(source)
        where properties(of: data, frame: frame)[kCGImagePropertyGPSDictionary] != nil {
            return true
        }
        let placeTags: Set<String> = ["photoshop:City", "photoshop:State", "photoshop:Country",
                                      "Iptc4xmpCore:Location", "Iptc4xmpCore:CountryCode"]
        return tagNames(of: data).contains { $0.hasPrefix("exif:GPS") || placeTags.contains($0) }
    }

    /// An iPhone-like photo: HEIC, rotated, with a GPS position and a city.
    static func iPhonePhoto() -> Data? {
        make(.heic, orientation: 6, gps: true, city: true)
    }

    /// The decoded pixels, drawn as 8-bit RGBA in the image's own colour
    /// space: two files with the same bitmap give the same bytes.
    static func pixels(of data: Data, frame: Int = 0) -> Data? {
        guard let source = source(data),
              let image = CGImageSourceCreateImageAtIndex(source, frame, nil),
              let space = image.colorSpace,
              let context = CGContext(
                data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                bytesPerRow: image.width * 4, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard let bytes = context.data else { return nil }
        return Data(bytes: bytes, count: image.width * image.height * 4)
    }

    /// False on a platform without an encoder for `type` (some simulators).
    static func canWrite(_ type: UTType) -> Bool {
        (CGImageDestinationCopyTypeIdentifiers() as? [String] ?? []).contains(type.identifier)
    }

    static var canWriteHEIC: Bool { canWrite(.heic) }
    static var canWriteAVIF: Bool { UTType("public.avif").map(canWrite) ?? false }
}

