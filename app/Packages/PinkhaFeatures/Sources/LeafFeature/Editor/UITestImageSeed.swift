import CoreGraphics
import Foundation
import ImageIO
import PinkhaFFI
import UIKit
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

    /// `--ui-test-insert-screenshot`: a picture with the proportions of an
    /// iPhone screenshot, taller than the screen at full width.
    static var insertsScreenshot: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-insert-screenshot")
    }

    static func phoneScreenshot() -> PickedImage? {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let size = CGSize(width: 1206, height: 2622)
        // Circles and fine lines: a stretched or upscaled picture shows.
        let png = UIGraphicsImageRenderer(size: size, format: format).pngData { context in
            UIColor(red: 0.09, green: 0.11, blue: 0.2, alpha: 1).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            UIColor(red: 0.95, green: 0.8, blue: 0.5, alpha: 1).setStroke()
            for row in 0..<6 {
                let circle = UIBezierPath(ovalIn: CGRect(x: 403, y: 60 + row * 430, width: 400, height: 400))
                circle.lineWidth = 6
                circle.stroke()
            }
        }
        return PickedImage(data: png, fileExtension: "png")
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

/// `--ui-test-verse`: the opened leaf receives a passage with Hebrew and two
/// comments, without going to the network.
enum UITestVerseSeed {
    static var isRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-verse")
    }

    static var catalog: [VerseCatalogBookFfi] {
        let json = #"[{"id":"ui-test","title":"Bereshit","french":"Genèse","hebrew":null,"units":[{"id":"ui-test-1","n":1,"title":"Bereshit 1","verse_count":40}]}]"#
        return (try? JSONDecoder().decode([VerseCatalogBookFfi].self, from: Data(json.utf8))) ?? []
    }

    /// The quoted verses, and enough after them for the list to scroll.
    static var unit: VersePassageFfi? {
        guard case .verse(_, let quoted?) = passage else { return nil }
        let others = (3...40).map { n in
            PassageVerseFfi(n: n, runs: [.text("Verset numéro \(n).", italic: false, strong: false, tone: .plain)])
        }
        return VersePassageFfi(
            bookTitle: quoted.bookTitle, bookFrench: quoted.bookFrench, unitNumber: quoted.unitNumber,
            verses: quoted.verses + others, fingerprint: quoted.fingerprint)
    }

    static var passage: BlockContentFfi {
        let plain = { (text: String) in PassageRunFfi.text(text, italic: false, strong: false, tone: .plain) }
        return .verse(
            reference: "ui-test/ui-test-1?v=1-2",
            passage: VersePassageFfi(
                bookTitle: "Bereshit", bookFrench: "Genèse", unitNumber: 1,
                verses: [
                    PassageVerseFfi(n: 1, runs: [
                        plain("Quand "),
                        .hebrew(transliteration: "bereshit", hebrew: "בְּרֵאשִׁית"),
                        .gloss([plain("sans article, donc « en un commencement » et non « au commencement », "),
                                .hebrew(transliteration: nil, hebrew: "רֵאשִׁית")]),
                        plain(" les cieux et la terre furent façonnés"),
                        .gloss([plain("un seul verbe, bara")]),
                        plain("."),
                    ]),
                    PassageVerseFfi(n: 2, runs: [plain("Et la terre était informe.")]),
                ],
                fingerprint: "ui-test"))
    }
}
