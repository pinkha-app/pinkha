import XCTest

// End-to-end tests (XCUITest): drives the app as a real user would.
// XCUITest stays on classic XCTest (Swift Testing does not cover UI).

@MainActor
final class HomeScreenUITests: XCTestCase {

    override func setUp() {
        super.setUp()
        continueAfterFailure = false
    }

    func testAppLaunchesAndShowsGreeting() {
        let app = XCUIApplication()
        app.launch()
        // The greeting is the navigationTitle of the Library root.
        // iOS 26 XCUITest subscripts (`app.staticTexts["X"]`) match the
        // accessibilityIdentifier, not the label — use a label predicate
        // and search the broader hierarchy.
        let greetings = ["Good morning.", "Good afternoon.", "Good evening."]
        let predicate = NSPredicate(format: "label IN %@", greetings)
        let header = app.staticTexts.element(matching: predicate)
        XCTAssertTrue(header.waitForExistence(timeout: 8))
    }

    func testThePlusOpensTheCreateSheet() {
        let app = XCUIApplication()
        // Without the opening: its fade would take the first touch.
        app.launchArguments = ["--ui-test-clean"]
        app.launch()
        app.startNewLeaf()
        // The creation sheet shows "New Leaf" as its navigationTitle.
        XCTAssertTrue(app.navigationBars["New Leaf"].waitForExistence(timeout: 3))
    }

    func testCancelCreateSheetClosesIt() {
        let app = XCUIApplication()
        // Without the opening: its fade would take the first touch.
        app.launchArguments = ["--ui-test-clean"]
        app.launch()
        app.startNewLeaf()
        XCTAssertTrue(app.navigationBars["New Leaf"].waitForExistence(timeout: 3))
        let cancel = app.buttons["Cancel"]
        XCTAssertTrue(cancel.waitForExistence(timeout: 2))
        cancel.tap()
        XCTAssertFalse(app.navigationBars["New Leaf"].waitForExistence(timeout: 2))
    }

    /// The menu opens upwards, where iOS reversed it.
    @MainActor func testTheCreationMenuStartsWithALeafAndEndsWithAShelf() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let menu = app.buttons["create-menu"]
        XCTAssertTrue(menu.waitForExistence(timeout: 30))
        menu.tap()
        let heights = ["New Leaf", "New Book", "New Shelf"].map { name -> CGFloat in
            let choice = app.buttons[name].firstMatch
            XCTAssertTrue(choice.waitForExistence(timeout: 5), name)
            return choice.frame.minY
        }
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "create-menu"
        shot.lifetime = .keepAlways
        add(shot)
        XCTAssertEqual(heights, heights.sorted())
    }
}

extension XCUIApplication {
    /// The `+` of the Library, then « New Leaf ».
    @MainActor func startNewLeaf(file: StaticString = #filePath, line: UInt = #line) {
        let menu = buttons["create-menu"]
        XCTAssertTrue(menu.waitForExistence(timeout: 8), "no + on this screen", file: file, line: line)
        menu.tap()
        let newLeaf = buttons["create-leaf"]
        XCTAssertTrue(newLeaf.waitForExistence(timeout: 3), "no New Leaf in the + menu", file: file, line: line)
        newLeaf.tap()
    }
}

private extension XCUIElementQuery {
    var lastMatch: XCUIElement { element(boundBy: count - 1) }
}

// iOS 26 XCUITest changed subscript behavior: `app.staticTexts["X"]` now
// matches by accessibilityIdentifier only, no longer by label/value. Tests
// that want to find SwiftUI `Text("X")` elements (which auto-derive their
// label from the string but have no identifier) must use label predicates.
extension XCUIElementQuery {
    func byLabel(_ label: String) -> XCUIElement {
        element(matching: NSPredicate(format: "label == %@", label))
    }
    func byLabelContaining(_ fragment: String) -> XCUIElement {
        element(matching: NSPredicate(format: "label CONTAINS %@", fragment))
    }
}
