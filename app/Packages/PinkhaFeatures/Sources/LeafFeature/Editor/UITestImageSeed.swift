import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// An opened leaf receives an iPhone-like photo (HEIC, GPS position):
/// `--ui-test-insert-heic` through `LeafViewModel.addImage`, the path every
/// image source takes; `--ui-test-cover-heic` through `saveCoverImage`, the
/// path of a picked cover. XCUITest cannot drive the photo picker on the
/// simulator; this lets it check what a real insertion stores. Same family
/// as `--ui-test-data` / `--ui-test-reader-customize`.
enum UITestImageSeed {
    static var insertsImage: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-insert-heic")
    }

    static var setsCover: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-cover-heic")
    }

    static func heicPhoto() -> PickedImage? {
        guard let space = CGColorSpace(name: CGColorSpace.displayP3),
              let context = CGContext(data: nil, width: 120, height: 80, bitsPerComponent: 8,
                                      bytesPerRow: 0, space: space,
                                      bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return nil }
        context.setFillColor(red: 0.2, green: 0.5, blue: 0.8, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 120, height: 80))
        guard let image = context.makeImage() else { return nil }
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, UTType.heic.identifier as CFString, 1, nil) else { return nil }
        let properties: [CFString: Any] = [
            kCGImagePropertyGPSDictionary: [kCGImagePropertyGPSLatitude: 38.72,
                                            kCGImagePropertyGPSLatitudeRef: "N"] as [CFString: Any],
        ]
        CGImageDestinationAddImage(destination, image, properties as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return PickedImage(data: output as Data, fileExtension: "heic")
    }
}
