import XCTest

/// Runs the app as a person would. The simulator's library needs at least one photo, which
/// every new simulator has.
@MainActor
final class ConvertTests: XCTestCase {
    override func setUp() async throws { continueAfterFailure = false }

    func testConvertsAPhoto() {
        let app = XCUIApplication()
        app.launch()
        keep(app, "1-start")

        app.buttons["Photos"].tap()
        let photo = app.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'")).firstMatch
        XCTAssert(photo.waitForExistence(timeout: 30), app.debugDescription)
        photo.tap()
        let add = app.buttons["Add"].exists ? app.buttons["Add"] : app.buttons["Done"]
        add.tap()

        let result = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'smaller' OR label CONTAINS 'larger'"))
        XCTAssert(result.firstMatch.waitForExistence(timeout: 60))
        XCTAssert(app.buttons["Share"].exists)
        keep(app, "2-result")

        app.buttons["Options"].tap()
        XCTAssert(app.switches["Web-friendly names"].waitForExistence(timeout: 5))
        keep(app, "3-options")
        app.buttons["Done"].tap()

        app.buttons["Devices"].tap()
        app.buttons["Add a device"].tap()
        XCTAssert(app.staticTexts["Looking for devices…"].waitForExistence(timeout: 10), app.debugDescription)
        keep(app, "4-devices")
    }

    private func keep(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
