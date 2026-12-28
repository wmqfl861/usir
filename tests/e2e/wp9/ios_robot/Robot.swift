// SPDX-License-Identifier: AGPL-3.0-only

import XCTest

/// Does on an iOS simulator what takes a user, for the scripts beside it:
/// `simctl` cannot tap. It is a UI test without an app of its own; `robot.sh`
/// starts it and gives it orders.
///
/// They are the files 1, 2, 3 and so on in the directory $DESK, with one line
/// each:
///
///     button <label>   presses this button of the system
///     notice <text>    taps on the notification that has this text
///     see <text>       only looks whether the system shows this text
///     badge <number>   looks for this number on the app's icon on the home
///                      screen, 0 for none
///     front <app>      only looks whether the app with this ID is in front
///     home             leaves the app that is in front
///     end
///
/// The robot waits 20 seconds for a button, a notification or a number to come
/// up. Then it writes "yes" into the file with ".done" after the number, or
/// "no" if there was nothing of the kind.
final class Robot: XCTestCase {
  /// The dialogs, the notifications and the home screen are all one app.
  private let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")

  func testFollowsOrders() throws {
    let desk = URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["DESK"]))
    for number in 1... {
      let order = try next(desk.appendingPathComponent("\(number)"))
      let answer = follow(order) ? "yes" : "no"
      try answer.write(to: desk.appendingPathComponent("\(number).done"), atomically: true, encoding: .utf8)
      if order == "end" { return }
    }
  }

  private func next(_ file: URL) throws -> String {
    while !FileManager.default.fileExists(atPath: file.path) { Thread.sleep(forTimeInterval: 0.1) }
    return try String(contentsOf: file, encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func follow(_ order: String) -> Bool {
    let words = order.split(separator: " ", maxSplits: 1).map(String.init)
    let text = words.count > 1 ? words[1] : ""
    switch words.first {
    case "button": return tap(system.buttons[text])
    case "notice": return tap(element(with: text))
    case "see": return element(with: text).exists
    case "badge": return badge(is: Int(text) ?? 0)
    case "front": return XCUIApplication(bundleIdentifier: text).state == .runningForeground
    case "home": XCUIDevice.shared.press(.home)
    case "end": break
    default: return false
    }
    return true
  }

  private func element(with text: String) -> XCUIElement {
    system.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
  }

  /// The icon says it as "3 new items".
  private func badge(is number: Int) -> Bool {
    let icon = system.icons["U社"].firstMatch
    guard icon.waitForExistence(timeout: 20) else { return false }
    let end = Date(timeIntervalSinceNow: 20)
    while (Int((icon.value as? String ?? "").prefix { $0.isNumber }) ?? 0) != number {
      guard Date() < end else { return false }
      Thread.sleep(forTimeInterval: 0.5)
    }
    return true
  }

  private func tap(_ element: XCUIElement) -> Bool {
    guard element.waitForExistence(timeout: 20) else { return false }
    // Where it is on the screen: a notification does not say that it can be tapped.
    element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    return true
  }
}
