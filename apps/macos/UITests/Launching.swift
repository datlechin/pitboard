import XCTest

/// Named as the core's fixtures are, which `fixture_names()` gives and the app's unit tests
/// hold to this list.
enum Fixture: String {
    case twoTools
    case oneTool
    case empty
    case firstLaunch
    case noClaudeCode
    case unnamed
    case onlyOne
    case readFailure
    case stuck
    case chatGPTOpen
    case claudeDesktop
    case claudeDesktopOpen
    case warmUp
    case leftInFile
    case loginReplaced
    case switchedByItself
    case signInsDue
    case antigravity
}

/// Every UI test case: a test stops at its first failure, and starts the app only here.
class FixtureTestCase: XCTestCase {
    override func setUpWithError() throws {
        try super.setUpWithError()
        continueAfterFailure = false
    }

    /// The app, started into `fixture`: nothing it does reaches the keychain, the network,
    /// launchd, the login items or an administrator's password.
    @MainActor
    func launch(_ fixture: Fixture, environment: [String: String] = [:]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment = environment
        app.launchEnvironment["PITBOARD_FIXTURE"] = fixture.rawValue
        app.launch()
        return app
    }

    // Settings opens centred, and a tall pane reaches under the Dock of CI's 768-point screen.
    @MainActor
    func raise(_ settings: XCUIElement) {
        move(settings, to: CGPoint(x: settings.frame.minX, y: 40))
    }

    @MainActor
    func move(_ window: XCUIElement, to origin: CGPoint) {
        let frame = window.frame
        let titleBar = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
            .withOffset(CGVector(dx: 0, dy: 10))
        titleBar.click(
            forDuration: 0.3,
            thenDragTo: titleBar.withOffset(
                CGVector(dx: origin.x - frame.minX, dy: origin.y - frame.minY)))
    }
}

@MainActor
extension XCUIApplication {
    func openMenu() {
        let item = statusItems.firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 10))
        item.click()
    }

    func openWindow() {
        openMenu()
        menuItem(Words.openPitboard).click()
        XCTAssertTrue(accountsWindow.waitForExistence(timeout: 5))
    }

    var accountsWindow: XCUIElement {
        windows["accounts"]
    }

    // Opens it, or brings it forward.
    func openFromWindowMenu(_ title: String) {
        let menu = menuBars.menuBarItems[Words.windowMenu]
        menu.click()
        menu.menuItems[title].click()
    }

    // The tip past a second account: what happens at a limit.
    func putTheTipsAway() {
        let tip = control("setup.atLimitUnchosen")
        XCTAssertTrue(tip.waitForExistence(timeout: 5))
        tip.buttons["setup.action.declineTip"].click()
        XCTAssertTrue(tip.waitForNonExistence(timeout: 5))
    }

    func openSettings() {
        openMenu()
        menuItem(Words.settings).click()
        XCTAssertTrue(windows[Words.general].waitForExistence(timeout: 5))
    }

    /// An item of the menu bar item's menu. The app keeps a main menu, hidden while it has
    /// no Dock icon, and its Settings…, Quit and Add Account… have the same titles, so the
    /// item is looked for under the menu bar item. An account's label is also an item of the
    /// submenu that opens its window, which comes later in the menu, so the first is taken.
    func menuItem(_ title: String) -> XCUIElement {
        statusItems.firstMatch.menuItems.matching(NSPredicate(format: "title == %@", title))
            .firstMatch
    }

    /// A button is looked for in the alert rather than in the whole app, which has a Touch
    /// Bar with a Cancel of its own.
    var alert: XCUIElement {
        sheets["alert"]
    }

    // AppKit names an alert's buttons by their order: the answer the model words, then Cancel
    // (docs/facts/macos-app.md).
    var alertAnswer: XCUIElement {
        alert.buttons["action-button-1"]
    }

    var alertCancel: XCUIElement {
        alert.buttons["action-button-2"]
    }

    // An alert of the app's own, over no window, as before Pitboard moves itself to the Trash.
    var dialog: XCUIElement {
        dialogs["alert"]
    }

    /// A text anywhere in the app whose words are `words`. A table keeps a cell's words in
    /// its value, which a subscript does not look at.
    func text(_ words: String) -> XCUIElement {
        text("==", words)
    }

    /// A control by its identifier, whatever kind macOS draws it as: a toggle in a grouped
    /// form is a switch on one version and a check box on another.
    func control(_ identifier: String) -> XCUIElement {
        descendants(matching: .any)[identifier]
    }

    func accountRow(_ qualified: String) -> XCUIElement {
        descendants(matching: .any)["account.\(qualified)"]
    }

    // The menu bar's menus are found whether open or not, and none holds Copy Email Address.
    var shortcutMenu: XCUIElement {
        menus.containing(NSPredicate(format: "title == %@", Words.copyEmail)).firstMatch
    }

    var accountMenu: XCUIElement {
        menuBars.menuBarItems[Words.accountMenu]
    }

    /// macOS titles an account's window with the account's label, then a dash and the page's
    /// title, so the title is the label or starts with it.
    func accountWindow(_ title: String) -> XCUIElement {
        windows.containing(.any, identifier: "account-window")
            .matching(
                NSPredicate(format: "title == %@ OR title BEGINSWITH %@", title, "\(title) ")
            )
            .firstMatch
    }

    var accountWindows: XCUIElementQuery {
        windows.containing(.any, identifier: "account-window")
    }

    var signInWindow: XCUIElement {
        windows["sign-in"]
    }

    var picker: XCUIElement {
        windows.containing(.any, identifier: "account-picker").firstMatch
    }

    /// Opens `link` as the Share extension hands it over: a Pitboard link of the debug build,
    /// opened through the system, which gives it to this app running in its fixture.
    /// `open(_:)` would launch a second copy of the app with it instead, which the test does
    /// not watch. Nothing is sent unless this app is running: the system would start a copy
    /// on the real home to answer it.
    func share(_ link: String) {
        guard state == .runningForeground || state == .runningBackground else {
            XCTFail("a link is shared only with the app running in its fixture")
            return
        }
        let encoded = link.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
        XCUIDevice.shared.system.open(URL(string: "pitboard-debug://open?url=\(encoded)")!)
    }
}

@MainActor
extension XCUIElement {
    /// The first text in this element whose words `comparison` accepts against `words`, a
    /// string operator such as `BEGINSWITH`. SwiftUI keeps a text's words in its value, and at
    /// times in its label, so both are looked at. A query for text that only starts with the
    /// words has to be a predicate: subscripting matches whole strings, and `containing`
    /// matches an element by what is inside it, which a text has nothing of. A web page has
    /// texts whose value is a number, which a string operator throws on, so the value is
    /// compared as a string.
    func text(_ comparison: String, _ words: String) -> XCUIElement {
        let format = "CAST(value, \"NSString\") \(comparison) %@ OR label \(comparison) %@"
        return staticTexts.matching(NSPredicate(format: format, words, words)).firstMatch
    }

    /// Waits for what `wait(for:toEqual:timeout:)` cannot compare, such as `value`, which is
    /// `Any?`, or a label holding more than the words.
    func wait(until format: String, timeout: TimeInterval) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: format), object: self)
        return XCTWaiter.wait(for: [expectation], timeout: timeout) == .completed
    }
}
