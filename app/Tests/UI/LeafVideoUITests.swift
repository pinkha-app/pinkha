import XCTest

final class LeafVideoUITests: XCTestCase {
    private let app = XCUIApplication()

    override func setUpWithError() throws {
        continueAfterFailure = false
        app.launchArguments = ["--ui-test-data", "--ui-test-video", "-pinkha.settings.appearance", "dark"]
    }

    private func open(_ extra: [String] = []) {
        app.launchArguments += extra
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testAVideoWaitsThenPlaysInTheLeafAndFullScreen() {
        open()
        let video = app.buttons["video-block"]
        XCTAssertTrue(video.waitForExistence(timeout: 20))
        XCTAssertEqual(video.label, "Video, River walk")
        XCTAssertTrue(app.descendants(matching: .any)["video-missing"].waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 2)
        XCTAssertTrue(video.exists, "nothing plays by itself")
        attach("video-poster")
        video.tap()
        let player = app.descendants(matching: .any)["video-player"].firstMatch
        XCTAssertTrue(player.waitForExistence(timeout: 5))
        XCTAssertFalse(video.exists)
        attach("video-playing")
        player.tap()
        let fullScreen = app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'full screen'")).firstMatch
        XCTAssertTrue(fullScreen.waitForExistence(timeout: 5), app.debugDescription)
        fullScreen.tap()
        Thread.sleep(forTimeInterval: 1)
        attach("video-full-screen")
    }

    func testThePickerOffersAVideoFromPhotosAndFiles() {
        open(["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXL"])
        XCTAssertTrue(app.buttons["video-block"].waitForExistence(timeout: 20))
        app.buttons["Hide Keyboard"].firstMatch.tap()
        Thread.sleep(forTimeInterval: 1)
        attach("video-large-text")
        let new = app.staticTexts.byLabel("New block")
        for _ in 0..<8 where !(new.exists && new.isHittable) { app.swipeUp() }
        attach("video-missing-large-text")
        // A swipe can put the caret in a block, and the button moves.
        let hide = app.buttons["Hide Keyboard"].firstMatch
        if hide.waitForExistence(timeout: 2) { hide.tap() }
        Thread.sleep(forTimeInterval: 1)
        for _ in 0..<4 where !new.isHittable { app.swipeUp() }
        new.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 5))
        let video = app.buttons["pick-video"]
        for _ in 0..<20 where !(video.exists && video.isHittable) { app.swipeUp(velocity: .slow) }
        video.tap()
        XCTAssertTrue(app.buttons["Photo Library"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Choose File"].exists)
        attach("video-sources")
        app.buttons["Choose File"].firstMatch.tap()
        sleep(3)
        attach("video-files")
    }
}
