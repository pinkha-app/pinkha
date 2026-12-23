import XCTest

/// A destructive menu entry is red whole: its words and its icon. The role
/// colours the words alone, and the icon took the leaf's accent.
final class DestructiveMenuUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    func testRemoveCoverHasARedIcon() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-long-leaves"]
        app.launch()
        let leaf = app.staticTexts.byLabel("Long Covered Leaf")
        XCTAssertTrue(leaf.waitForExistence(timeout: 8))
        leaf.tap()
        let change = app.buttons["Change cover"].firstMatch
        XCTAssertTrue(change.waitForExistence(timeout: 8))
        change.tap()

        let remove = app.buttons["Remove cover"].firstMatch
        XCTAssertTrue(remove.waitForExistence(timeout: 5))
        for _ in 0..<4 where !remove.isHittable { app.buttons["Aurora"].firstMatch.swipeUp() }
        XCTAssertTrue(remove.isHittable)
        // The menu settles before its colours are read.
        Thread.sleep(forTimeInterval: 0.8)

        let shot = remove.screenshot()
        let kept = XCTAttachment(screenshot: app.screenshot())
        kept.name = "remove-cover"
        kept.lifetime = .keepAlways
        add(kept)

        let (red, other) = try colouredPixels(ofLeading: 0.28, in: shot.image)
        XCTAssertGreaterThan(red, 40, "the icon is not red")
        XCTAssertLessThan(other, red / 10, "the icon wears another colour")
    }

    /// Vivid pixels in the leading part of a picture: red ones, and others.
    private func colouredPixels(ofLeading share: CGFloat, in image: UIImage) throws -> (red: Int, other: Int) {
        let source = try XCTUnwrap(image.cgImage)
        let width = Int(CGFloat(source.width) * share), height = source.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let context = try XCTUnwrap(CGContext(
            data: &bytes, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.draw(source, in: CGRect(x: 0, y: 0, width: source.width, height: height))
        var red = 0, other = 0
        for i in stride(from: 0, to: bytes.count, by: 4) {
            let r = Int(bytes[i]), g = Int(bytes[i + 1]), b = Int(bytes[i + 2])
            guard max(r, g, b) - min(r, g, b) > 90 else { continue }
            if r > g + 80, r > b + 80, abs(g - b) < 60 { red += 1 } else { other += 1 }
        }
        return (red, other)
    }
}
