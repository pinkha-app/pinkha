import XCTest

/// The Recents tab as a finger uses it. The gestures are the point: a card
/// that swipes, one that is carried, the capsule that slides from group to
/// group, each on the same screen and none stealing the other's move.
///
/// The cards come from `--ui-test-recents`: invented leaves, three groups.
/// Every test leaves a screenshot of what it saw.
@MainActor
final class RecentsUITests: XCTestCase {
    override func setUp() {
        super.setUp()
        continueAfterFailure = false
    }

    private func openRecents(_ extra: [String] = [], in language: String = "fr") -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--store-screenshots", "--screen", "recents",
            "-AppleLanguages", "(\(language))", "-AppleLocale", language == "fr" ? "fr_FR" : "en_US",
        ] + (extra.contains("--ui-test-recents") ? extra : ["--ui-test-recents"] + extra)
        app.launch()
        XCTAssertTrue(app.buttons["tab-search-button"].waitForExistence(timeout: 30), "Recents did not open")
        // The cards come in, and their pages are drawn.
        sleep(4)
        return app
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func cards(_ app: XCUIApplication) -> XCUIElementQuery {
        app.buttons.matching(identifier: "tab-card")
    }

    private func labels(_ app: XCUIApplication) -> [String] {
        cards(app).allElementsBoundByIndex.map(\.label)
    }

    private func groupSwitcher(_ app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)["group-switcher"]
    }

    /// Slides the capsule: to its left, the next group; to its right, the
    /// one before.
    private func slideGroups(_ app: XCUIApplication, to side: CGFloat) {
        let bar = groupSwitcher(app)
        bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 0.25, thenDragTo: bar.coordinate(withNormalizedOffset: CGVector(dx: side, dy: 0.5)),
            withVelocity: 180, thenHoldForDuration: 0.4)
        sleep(2)
    }

    /// #781: a leaf left on a sideways iPhone keeps an upright card.
    func testALeafLeftSidewaysKeepsAnUprightCard() {
        let app = openRecents()
        defer { XCUIDevice.shared.orientation = .portrait }
        keep("sideways-before")
        cards(app).firstMatch.tap()
        sleep(3)
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(3)
        app.swipeUp()
        sleep(1)
        keep("sideways-leaf")
        tab("Bureau", in: app).tap()
        sleep(4)
        keep("sideways-desk")
        XCUIDevice.shared.orientation = .portrait
        sleep(5)
        keep("sideways-after")
        XCTAssertTrue(cards(app).firstMatch.exists)
    }

    private func middle(of card: XCUIElement) -> XCUICoordinate {
        card.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    }

    private func tab(_ name: String, in app: XCUIApplication) -> XCUIElement {
        app.tabBars.buttons[name].firstMatch
    }

    private func waitUntilSelected(_ element: XCUIElement) -> Bool {
        let selected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == true"), object: element)
        return XCTWaiter().wait(for: [selected], timeout: 5) == .completed
    }

    // MARK: - Opening

    func testTheGroupsAreAtTheBottomOnArrival() {
        let app = openRecents()
        let bar = groupSwitcher(app)
        XCTAssertTrue(bar.waitForExistence(timeout: 5))
        XCTAssertTrue(bar.isHittable)
        XCTAssertLessThan(bar.frame.maxY, app.tabBars.firstMatch.frame.minY + 1)
    }

    /// A short name alone sat against the left edge of its capsule.
    func testALoneShortNameIsInTheMiddleOfItsCapsule() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        XCTAssertTrue(tab("Desk", in: app).waitForExistence(timeout: 30))
        tab("Desk", in: app).tap()
        XCTAssertTrue(groupSwitcher(app).waitForExistence(timeout: 5))
        sleep(2)
        XCTAssertEqual(groupSwitcher(app).value as? String, "Desk")
        keep("lone-group")
        let picture = XCTAttachment(screenshot: groupSwitcher(app).screenshot())
        picture.name = "lone-capsule"
        picture.lifetime = .keepAlways
        add(picture)
    }

    func testTheTabCanBeTurnedOff() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "-pinkha.settings.showsRecentsTab", "NO",
                               "-AppleLanguages", "(fr)", "-AppleLocale", "fr_FR"]
        app.launch()
        XCTAssertTrue(tab("Bibliothèque", in: app).waitForExistence(timeout: 20))
        XCTAssertFalse(tab("Bureau", in: app).exists)
    }

    /// Creating a group used to throw the names off their capsule.
    func testTheCapsuleKeepsItsNamesAfterItsTap() {
        nameANewGroup("Essai")
    }

    /// Its lens would cover the two buttons.
    func testALongNameStaysBetweenTheButtons() {
        nameANewGroup("Un nom de groupe vraiment beaucoup trop long")
    }

    private func nameANewGroup(_ name: String) {
        let app = openRecents()
        // On the first name: a tap on another one goes to its group.
        groupSwitcher(app).coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).tap()
        let newGroup = app.buttons["Nouveau groupe vide"]
        XCTAssertTrue(newGroup.waitForExistence(timeout: 5))
        sleep(1)
        newGroup.tap()
        let alert = app.alerts.firstMatch
        XCTAssertTrue(alert.waitForExistence(timeout: 5))
        alert.textFields.firstMatch.typeText(name)
        alert.buttons["Créer"].tap()
        sleep(1)
        app.swipeDown(velocity: .fast)
        sleep(2)
        keep("capsule-\(name.prefix(6))")
        XCTAssertEqual(groupSwitcher(app).value as? String, name)
    }

    func testTheGridShowsTheOpenLeaves() {
        let app = openRecents()
        XCTAssertGreaterThanOrEqual(cards(app).count, 4)
        keep("grid")
    }

    func testTappingACardOpensItsLeaf() {
        let app = openRecents()
        let title = cards(app).element(boundBy: 1).label
        middle(of: cards(app).element(boundBy: 1)).tap()
        let library = tab("Bibliothèque", in: app)
        XCTAssertTrue(library.waitForExistence(timeout: 6))
        XCTAssertTrue(waitUntilSelected(library), "the leaf opens in the Library")
        sleep(1)
        keep("opened")
        XCTAssertFalse(app.buttons["create-menu"].isHittable, "the Library shows its home, not the leaf")
        tab("Bureau", in: app).tap()
        XCTAssertTrue(app.buttons["tab-search-button"].waitForExistence(timeout: 6), "the cards are gone")
        sleep(1)
        let active = app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND value == 'En lecture'"))
        XCTAssertEqual(active.firstMatch.label, title, "the leaf just read is not the one being read")
        XCTAssertEqual(cards(app).element(boundBy: 0).label, title, "the leaf just read does not come first")
        keep("back")
    }

    /// Far down the Desk, the leaf just read is still in sight on coming back.
    func testTheLeafJustReadIsInSightFromFarDown() {
        let app = openRecents(["--ui-test-recents", "40"])
        for _ in 0..<3 { app.swipeUp() }
        sleep(1)
        guard let card = cards(app).allElementsBoundByIndex.first(where: {
            (0.3...0.7).contains($0.frame.midY / app.frame.height)
        }) else {
            return XCTFail("no card in sight")
        }
        let title = card.label
        middle(of: card).tap()
        XCTAssertTrue(waitUntilSelected(tab("Bibliothèque", in: app)))
        sleep(1)
        tab("Bureau", in: app).tap()
        sleep(2)
        let read = app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND label == %@", title))
        XCTAssertTrue(read.firstMatch.exists && read.firstMatch.isHittable, "« \(title) » has to be looked for")
        keep("back-from-far-down")
    }

    func testMovingACardByHandFreesTheArrangement() {
        let app = openRecents()
        func openSortMenu() {
            app.buttons["options-menu"].tap()
            let sort = app.buttons["Trier par"]
            XCTAssertTrue(sort.waitForExistence(timeout: 5))
            sort.tap()
        }
        openSortMenu()
        let latest = app.buttons["Dernière ouverte"]
        XCTAssertTrue(latest.waitForExistence(timeout: 5))
        XCTAssertTrue(latest.isSelected, "last opened is not the order to begin with")
        keep("sort-menu")
        latest.tap()
        sleep(1)
        let first = middle(of: cards(app).element(boundBy: 0)), second = middle(of: cards(app).element(boundBy: 1))
        first.press(forDuration: 0.7, thenDragTo: second, withVelocity: 300, thenHoldForDuration: 0.5)
        sleep(2)
        openSortMenu()
        XCTAssertTrue(app.buttons["Disposition libre"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Disposition libre"].isSelected, "the card moved by hand would go back")
    }

    // MARK: - The menu

    func testSettingACardAsReadingMovesTheMark() {
        let app = openRecents()
        func sort(by order: String) {
            app.buttons["options-menu"].tap()
            app.buttons["Trier par"].tap()
            app.buttons[order].tap()
            sleep(2)
        }
        middle(of: cards(app).element(boundBy: 1)).press(forDuration: 1)
        XCTAssertTrue(app.buttons["Copier la référence"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Marquer comme en lecture"].exists, "the first card is the one being read")
        keep("card-menu-last-opened")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5)).tap()
        sleep(1)
        sort(by: "Disposition libre")
        guard let card = (0..<4).map({ cards(app).element(boundBy: $0) })
            .first(where: { ($0.value as? String) != "En lecture" }) else { return XCTFail("all are being read") }
        middle(of: card).press(forDuration: 1)
        let entry = app.buttons["Marquer comme en lecture"]
        XCTAssertTrue(entry.waitForExistence(timeout: 5))
        keep("card-menu")
        entry.tap()
        sleep(2)
        XCTAssertEqual(card.value as? String, "En lecture")
        keep("reading-moved")
        let read = card.label
        sort(by: "Dernière ouverte")
        XCTAssertEqual(cards(app).element(boundBy: 0).label, read, "the leaf being read does not come first")
    }

    func testOneTapOnAnAlertButtonIsEnough() {
        let app = openRecents()
        app.buttons["options-menu"].tap()
        let manage = app.buttons["Gérer les groupes"]
        XCTAssertTrue(manage.waitForExistence(timeout: 5))
        keep("options-menu")
        manage.tap()
        let newGroup = app.buttons["Nouveau groupe vide"]
        XCTAssertTrue(newGroup.waitForExistence(timeout: 5))
        sleep(1)
        keep("groups")
        newGroup.tap()
        let alert = app.alerts.firstMatch
        XCTAssertTrue(alert.waitForExistence(timeout: 5))
        alert.buttons["Annuler"].tap()
        XCTAssertTrue(alert.waitForNonExistence(timeout: 3), "one tap was not enough")
    }

    // MARK: - Groups

    func testSlidingTheCapsuleGoesFromGroupToGroup() {
        let app = openRecents()
        let before = labels(app)
        let title = app.staticTexts.matching(identifier: "group-title")
        slideGroups(app, to: 0.1)
        keep("second-group")
        XCTAssertNotEqual(labels(app), before)
        XCTAssertTrue(title.containing(NSPredicate(format: "label == 'Garden'")).firstMatch.exists
                      || title.allElementsBoundByIndex.contains { $0.label == "Garden" })
        slideGroups(app, to: 0.95)
        XCTAssertEqual(labels(app), before, "going and coming back changed the cards")
    }

    // MARK: - Going from group to group, and making one

    private func title(_ name: String, in app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "identifier == 'group-title' AND label == %@", name)).firstMatch
    }

    private func goToTheLastGroup(_ app: XCUIApplication) {
        slideGroups(app, to: 0.1)
        slideGroups(app, to: 0.1)
    }

    private func pull(_ bar: XCUIElement, by distance: CGFloat) {
        let start = bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        start.press(
            forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: -distance, dy: 0)), withVelocity: 160,
            thenHoldForDuration: 0.8)
    }

    func testPullingTheBarPastTheLastGroupMakesOne() {
        let app = openRecents()
        goToTheLastGroup(app)
        pull(groupSwitcher(app), by: 185)
        let name = app.textFields["new-group-name"]
        XCTAssertTrue(name.waitForExistence(timeout: 5), "no group to name")
        sleep(1)
        keep("naming-the-new-group")
        name.typeText("Voyage")
        app.buttons["create-new-group"].tap()
        XCTAssertTrue(title("Voyage", in: app).waitForExistence(timeout: 5))
        sleep(3)
        keep("the-new-group")
        XCTAssertEqual(groupSwitcher(app).value as? String, "Voyage")
    }

    func testAShortPullMakesNothing() {
        let app = openRecents()
        goToTheLastGroup(app)
        let last = groupSwitcher(app).value as? String
        pull(groupSwitcher(app), by: 60)
        sleep(2)
        XCTAssertFalse(app.textFields["new-group-name"].exists)
        XCTAssertEqual(groupSwitcher(app).value as? String, last)
        keep("after-a-short-pull")
    }

    func testCancellingTheNewGroupComesBack() {
        let app = openRecents()
        goToTheLastGroup(app)
        let last = groupSwitcher(app).value as? String
        pull(groupSwitcher(app), by: 185)
        XCTAssertTrue(app.buttons["cancel-new-group"].waitForExistence(timeout: 5))
        app.buttons["cancel-new-group"].tap()
        sleep(2)
        XCTAssertFalse(app.textFields["new-group-name"].exists)
        XCTAssertEqual(groupSwitcher(app).value as? String, last)
        XCTAssertTrue(groupSwitcher(app).isHittable)
        keep("after-cancelling")
    }

    /// From the title: on a card, a push to the left closes it.
    func testSwipingThePageGoesFromGroupToGroup() {
        let app = openRecents()
        let before = labels(app)
        let main = groupSwitcher(app).value as? String
        let titlePoint = app.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.17))
        titlePoint.press(
            forDuration: 0.03, thenDragTo: titlePoint.withOffset(CGVector(dx: -260, dy: 0)), withVelocity: .fast,
            thenHoldForDuration: 0)
        sleep(2)
        XCTAssertNotEqual(groupSwitcher(app).value as? String, main)
        keep("swiped-to-the-next-group")
        let card = middle(of: cards(app).firstMatch)
        card.press(
            forDuration: 0.03, thenDragTo: card.withOffset(CGVector(dx: 260, dy: 0)), withVelocity: .fast,
            thenHoldForDuration: 0)
        sleep(2)
        XCTAssertEqual(groupSwitcher(app).value as? String, main)
        XCTAssertEqual(labels(app), before)
    }

    func testAGroupIsFoundWhereItWasScrolled() {
        let app = openRecents()
        app.swipeUp(velocity: .slow)
        sleep(2)
        let places = cards(app).allElementsBoundByIndex.map(\.frame.minY)
        keep("before-leaving")
        goToTheLastGroup(app)
        slideGroups(app, to: 0.95)
        slideGroups(app, to: 0.95)
        sleep(1)
        keep("after-coming-back")
        XCTAssertEqual(cards(app).allElementsBoundByIndex.map(\.frame.minY).first ?? 0, places.first ?? 1, accuracy: 2)
    }

    // MARK: - Undoing

    func testAClosedCardComesBack() {
        let app = openRecents()
        let before = labels(app)
        let places = cards(app).allElementsBoundByIndex.map(\.frame)
        let start = middle(of: cards(app).element(boundBy: 1))
        start.press(
            forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -420, dy: 0)), withVelocity: .fast,
            thenHoldForDuration: 0)
        let undo = app.buttons["brief-message-undo"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        XCTAssertFalse(labels(app).contains(before[1]))
        keep("offer-to-undo")
        undo.tap()
        sleep(2)
        keep("undone")
        XCTAssertEqual(labels(app), before)
        XCTAssertEqual(cards(app).allElementsBoundByIndex.map(\.frame), places)
        XCTAssertFalse(undo.exists)
    }

    func testADeletedGroupComesBackFromTheSheet() {
        let app = openRecents()
        groupSwitcher(app).coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).tap()
        let garden = app.buttons.matching(NSPredicate(format: "label == 'Garden'")).firstMatch
        XCTAssertTrue(garden.waitForExistence(timeout: 5))
        sleep(1)
        garden.swipeLeft(velocity: .slow)
        XCTAssertTrue(app.buttons["Renommer"].firstMatch.waitForExistence(timeout: 5))
        keep("rename-and-delete")
        app.buttons["Supprimer"].firstMatch.tap()
        let undo = app.buttons["brief-message-undo"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        sleep(1)
        XCTAssertFalse(garden.exists)
        keep("group-deleted")
        undo.tap()
        XCTAssertTrue(garden.waitForExistence(timeout: 5))
    }

    func testTheOfferToUndoHoldsAtALargeTextSize() {
        let app = openRecents(["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"])
        let start = middle(of: cards(app).firstMatch)
        start.press(
            forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -420, dy: 0)), withVelocity: .fast,
            thenHoldForDuration: 0)
        let undo = app.buttons["brief-message-undo"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        sleep(1)
        keep("offer-to-undo-large")
        XCTAssertTrue(undo.isHittable)
    }

    func testHoldingTheCapsuleOpensItsMenu() {
        let app = openRecents()
        groupSwitcher(app).press(forDuration: 1.2)
        for entry in ["Gérer les groupes", "Sélectionner des feuilles", "Copier les références", "Tout enlever du bureau"] {
            XCTAssertTrue(app.buttons[entry].waitForExistence(timeout: 5), "« \(entry) » is missing")
        }
        keep("capsule-menu")
        app.buttons["Sélectionner des feuilles"].tap()
        XCTAssertTrue(app.buttons["done-selecting-button"].waitForExistence(timeout: 5))
    }

    func testHoldingThePillLeavesTheBarInPlace() {
        let app = openRecents()
        let bar = groupSwitcher(app)
        let place = bar.frame
        let pill = bar.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5))
        let entry = app.buttons["Gérer les groupes"]
        for _ in 0..<2 {
            pill.press(forDuration: 1.5)
            XCTAssertTrue(entry.waitForExistence(timeout: 5), "no menu")
            XCTAssertEqual(bar.frame, place)
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)).tap()
            sleep(2)
            XCTAssertFalse(app.buttons["Nouveau groupe vide"].exists, "the long press counted as a tap")
        }
        pill.tap()
        XCTAssertTrue(app.buttons["Nouveau groupe vide"].waitForExistence(timeout: 5), "a tap no longer opens the list")
    }

    /// Each one counts: the finger lifted as soon as the menu is out or long
    /// after, the menu closed from outside or by an entry.
    func testEveryLongPressOpensTheMenu() {
        let app = openRecents()
        let pill = groupSwitcher(app).coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5))
        let outside = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12))
        let entry = app.buttons["Copier les références"]
        var missed: [Int] = []
        for (rank, duration) in [0.6, 0.6, 0.8, 1.5, 0.6, 2.5, 0.7].enumerated() {
            pill.press(forDuration: duration)
            guard entry.waitForExistence(timeout: 2) else { missed.append(rank); continue }
            if rank.isMultiple(of: 2) { outside.tap() } else { entry.tap() }
            XCTAssertTrue(entry.waitForNonExistence(timeout: 3))
        }
        XCTAssertEqual(missed, [])
    }

    /// The frame of the leaf being read gives way, rises and slides with its
    /// card. The film tells; this only makes the gestures.
    func testTheFrameFollowsItsCard() {
        let app = openRecents()
        let card = app.buttons.matching(
            NSPredicate(format: "identifier == 'tab-card' AND value == 'En lecture'")).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: 5))
        let finger = card.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.4))
        finger.press(forDuration: 1.2)
        let entry = app.buttons["Épingler la feuille"]
        XCTAssertTrue(entry.waitForExistence(timeout: 5))
        sleep(1)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.08)).tap()
        XCTAssertTrue(entry.waitForNonExistence(timeout: 5))
        sleep(2)
        finger.press(
            forDuration: 0.05, thenDragTo: finger.withOffset(CGVector(dx: -70, dy: 0)), withVelocity: .slow,
            thenHoldForDuration: 0.6)
        sleep(2)
        XCTAssertTrue(card.exists)
    }

    /// A single group has nowhere to slide to: the bar gives a little, and
    /// comes back to its place.
    func testTheBarOfASingleGroupComesBackToItsPlace() {
        let app = openRecents(["--ui-test-recents", "6"])
        let bar = groupSwitcher(app)
        let atRest = bar.frame
        let pill = bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        for reach in [30.0, -30, 90] {
            pill.press(forDuration: 0.05, thenDragTo: pill.withOffset(CGVector(dx: reach, dy: 0)),
                       withVelocity: reach == 90 ? .fast : .slow, thenHoldForDuration: 0.4)
            sleep(3)
            XCTAssertEqual(bar.frame.midX, atRest.midX, accuracy: 1)
            XCTAssertEqual(bar.frame.width, atRest.width, accuracy: 1)
        }
    }

    /// Filmed: the pill of a short name swelled to three times its width,
    /// then to a line (2027-01-01).
    func testShortNamesAreTouchedInTurn() {
        let app = openRecents(["--ui-test-recents", "short-names"])
        let bar = groupSwitcher(app)
        for (place, name) in [(0.6, "lol"), (0.9, "ok"), (0.5, "lol"), (0.15, "Bureau")] {
            bar.coordinate(withNormalizedOffset: CGVector(dx: place, dy: 0.5)).tap()
            sleep(2)
            XCTAssertEqual(bar.value as? String, name)
        }
    }

    func testShortTapsGoToTheirGroupAndLeaveTheBarAtRest() {
        let app = openRecents()
        let bar = groupSwitcher(app)
        for _ in 0..<2 {
            bar.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.5)).tap()
            sleep(2)
            XCTAssertEqual(bar.value as? String, "Garden")
            bar.coordinate(withNormalizedOffset: CGVector(dx: 0.08, dy: 0.5)).tap()
            sleep(2)
            XCTAssertEqual(bar.value as? String, "Bureau")
        }
        XCTAssertFalse(app.buttons["Nouveau groupe vide"].exists)
        keep("after-short-taps")
    }

    func testSlidingTheNamesSlowly() {
        let app = openRecents()
        let bar = groupSwitcher(app)
        let start = bar.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5))
        start.press(
            forDuration: 0.2, thenDragTo: start.withOffset(CGVector(dx: -110, dy: 0)), withVelocity: 40,
            thenHoldForDuration: 0.5)
        sleep(3)
        XCTAssertNotEqual(bar.value as? String, "Bureau")
        keep("after-a-slow-slide")
    }

    func testTheBookOrderIsTheLastWayToSort() {
        let app = openRecents()
        app.descendants(matching: .any)["options-menu"].firstMatch.tap()
        let sort = app.buttons["Trier par"].firstMatch
        XCTAssertTrue(sort.waitForExistence(timeout: 5))
        keep("options-menu")
        sort.tap()
        let heights = ["Dernière ouverte", "Disposition libre", "Ordre du livre"].map { name -> CGFloat in
            let entry = app.buttons[name].firstMatch
            XCTAssertTrue(entry.waitForExistence(timeout: 5), "« \(name) » is missing")
            return entry.frame.minY
        }
        keep("sort-menu")
        XCTAssertEqual(heights, heights.sorted())
    }

    // MARK: - Closing and carrying

    func testSwipingACardClosesIt() {
        let app = openRecents()
        let before = labels(app)
        let start = middle(of: cards(app).element(boundBy: 1))
        start.press(
            forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -420, dy: 0)), withVelocity: .fast,
            thenHoldForDuration: 0)
        sleep(2)
        XCTAssertFalse(labels(app).contains(before[1]), "the swipe did not close the card")
        keep("closed")
    }

    func testAShortSwipeLetsTheCardComeBack() {
        let app = openRecents()
        let before = labels(app)
        let start = middle(of: cards(app).element(boundBy: 1))
        start.press(
            forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -60, dy: 0)), withVelocity: 200,
            thenHoldForDuration: 0.4)
        sleep(2)
        XCTAssertEqual(labels(app), before)
    }

    func testCarryingACardOverItsNeighbourSwapsThem() {
        let app = openRecents()
        let before = labels(app)
        middle(of: cards(app).element(boundBy: 1)).press(
            forDuration: 0.7, thenDragTo: middle(of: cards(app).element(boundBy: 0)), withVelocity: 200,
            thenHoldForDuration: 0.5)
        sleep(2)
        let after = labels(app)
        XCTAssertEqual(after[0], before[1])
        XCTAssertEqual(after[1], before[0])
        keep("carried")
    }

    func testLettingGoWithoutSwappingBringsTheCardBack() {
        let app = openRecents()
        let before = labels(app)
        let grip = middle(of: cards(app).element(boundBy: 1))
        grip.press(
            forDuration: 0.7, thenDragTo: grip.withOffset(CGVector(dx: 0, dy: -120)), withVelocity: 250,
            thenHoldForDuration: 0.3)
        sleep(2)
        XCTAssertEqual(labels(app), before)
    }

    func testTwoDragsInARow() {
        let app = openRecents()
        let first = middle(of: cards(app).element(boundBy: 0)), second = middle(of: cards(app).element(boundBy: 1))
        first.press(forDuration: 0.6, thenDragTo: second, withVelocity: 400, thenHoldForDuration: 0.1)
        first.press(forDuration: 0.6, thenDragTo: second, withVelocity: 400, thenHoldForDuration: 0.1)
        sleep(2)
        XCTAssertEqual(app.state, .runningForeground)
        XCTAssertGreaterThanOrEqual(cards(app).count, 4)
    }

    func testACardHeldAtTheBottomScrollsTheGrid() {
        let app = openRecents(["--ui-test-recents", "40"])
        let held = cards(app).element(boundBy: 2)
        let name = held.label, top = cards(app).element(boundBy: 0).label
        let window = app.windows.firstMatch
        middle(of: held).press(
            forDuration: 0.7, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.85)),
            withVelocity: 300, thenHoldForDuration: 3)
        sleep(2)
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND label == %@", top))
            .firstMatch.isHittable, "the grid did not scroll")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND label == %@", name))
            .firstMatch.exists, "the held card is gone")
        keep("scrolled-by-the-edge")
    }

    // MARK: - Selection

    func testASelectionSpansTheGroups() {
        let app = openRecents()
        app.buttons["options-menu"].tap()
        app.buttons["Sélectionner des feuilles"].tap()
        let done = app.buttons["done-selecting-button"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        let count = app.staticTexts["selection-count"]
        XCTAssertFalse(count.exists)
        let active = app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND value == 'En lecture'"))
        XCTAssertEqual(active.count, 0, "the mark of the card being read stays in selection")

        middle(of: cards(app).element(boundBy: 1)).tap()
        XCTAssertTrue(count.waitForExistence(timeout: 5))
        XCTAssertEqual(count.label, "1 sélectionnée")
        keep("selection")
        slideGroups(app, to: 0.1)
        XCTAssertEqual(count.label, "1 sélectionnée")
        middle(of: cards(app).element(boundBy: 0)).tap()
        sleep(1)
        XCTAssertEqual(count.label, "2 sélectionnées")
        slideGroups(app, to: 0.95)
        XCTAssertEqual(count.label, "2 sélectionnées")
        XCTAssertTrue(cards(app).element(boundBy: 1).isSelected)
        done.tap()
        XCTAssertTrue(app.buttons["options-menu"].waitForExistence(timeout: 5))
    }

    // MARK: - Search

    func testSearchingTheCards() {
        let app = openRecents()
        let all = labels(app)
        app.buttons["tab-search-button"].tap()
        let close = app.buttons["tab-search-close"]
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "the search opens without its keyboard")
        sleep(1)
        keep("search-veil")
        let word = String(all[1].prefix(6))
        app.typeText(word)
        sleep(1)
        keep("search-found")
        XCTAssertTrue(labels(app).contains(all[1]))
        XCTAssertLessThan(labels(app).count, all.count)
        close.tap()
        sleep(1)
        XCTAssertEqual(labels(app), all)
    }

    /// Two cards side by side left two letters of each title, and the bar of
    /// the selection went off the screen with the button that ends it.
    func testTheScreenHoldsAtALargeTextSize() {
        let app = openRecents(["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"])
        let screen = app.windows.firstMatch.frame
        let first = app.buttons.matching(identifier: "tab-card").firstMatch
        XCTAssertGreaterThan(first.frame.width, screen.width * 0.8)
        app.buttons["options-menu"].tap()
        app.buttons["Sélectionner des feuilles"].tap()
        first.tap()
        let done = app.buttons["done-selecting-button"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        keep("large-text-selection")
        XCTAssertTrue(screen.contains(done.frame), "\(done.frame)")
        done.tap()
        XCTAssertTrue(app.buttons["options-menu"].waitForExistence(timeout: 5))
    }
}
