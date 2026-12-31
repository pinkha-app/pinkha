#if canImport(UIKit)
import UIKit

/// `--ui-test-cover-menu`: a covers folder with recent pictures, one of them
/// twice, and recent icons of both kinds. The photo picker cannot be driven
/// by XCUITest on the simulator.
enum UITestCoverSeed {
    static func plant() throws {
        let directory = try CoverImageStorage.directory()
        let pictures: [(name: String, colours: [UIColor])] = [
            ("dunes", [.systemOrange, .systemBrown]), ("lagoon", [.systemTeal, .systemIndigo]),
            ("orchard", [.systemGreen, .systemYellow]), ("dusk", [.systemPink, .systemPurple]),
            ("ember", [.systemRed, .black]), ("mist", [.systemGray, .systemBlue]),
        ]
        for (index, picture) in pictures.enumerated() {
            let jpeg = landscape(picture.colours)
            for copy in index == 0 ? ["", "-again"] : [""] {
                let file = directory.appendingPathComponent("ui-test-\(picture.name)\(copy).jpg")
                try jpeg.write(to: file)
                try FileManager.default.setAttributes(
                    [.modificationDate: Date.now.addingTimeInterval(Double(index))], ofItemAtPath: file.path)
            }
        }
        UserDefaults.standard.set(["📜", "sf:book.closed.fill", "✨", "sf:leaf.fill"],
                                  forKey: "leaf.icon.recentEmojis")
    }

    private static func landscape(_ colours: [UIColor]) -> Data {
        let size = CGSize(width: 1200, height: 800)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: size, format: format).jpegData(withCompressionQuality: 0.8) { context in
            colours[0].setFill()
            context.fill(CGRect(origin: .zero, size: size))
            colours[1].setFill()
            UIBezierPath(ovalIn: CGRect(x: -200, y: 380, width: 1000, height: 800)).fill()
            UIBezierPath(ovalIn: CGRect(x: 850, y: 120, width: 180, height: 180)).fill()
        }
    }
}
#endif
