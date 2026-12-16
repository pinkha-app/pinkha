import XCTest

// A photo inserted into a leaf is stored as a JPEG, which Obsidian can show.
//
// The photo picker and the camera cannot be driven on the simulator, so
// `--ui-test-insert-heic` hands the opened leaf an iPhone-like HEIC through
// `LeafViewModel.addImage` — the path every image source takes. The image
// row names its file in its accessibility identifier (never spoken).

final class ImageInsertionUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    func testAnInsertedHEICPhotoIsShownFromAJPEGFile() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-insert-heic"]
        app.launch()

        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()

        let picture = app.images
            .matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'"))
            .firstMatch
        XCTAssertTrue(picture.waitForExistence(timeout: 15), "the inserted image never showed")
        XCTAssertTrue(picture.identifier.hasSuffix(".jpg"),
                      "stored as \(picture.identifier), not as a JPEG")
    }

    /// Covers follow the same rules (`--ui-test-cover-heic`): a HEIC cover
    /// is shown from `<leafId>.jpg`.
    func testAHEICCoverIsShownFromAJPEGFile() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-cover-heic"]
        app.launch()

        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()

        let cover = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH 'leaf-cover-'"))
            .firstMatch
        XCTAssertTrue(cover.waitForExistence(timeout: 15), "the cover never showed")
        XCTAssertTrue(cover.identifier.hasSuffix(".jpg"),
                      "stored as \(cover.identifier), not as a JPEG")
    }
}
