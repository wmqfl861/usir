// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit

/// Has the core library rest before the system suspends the app; the Dart half
/// is app/lib/platform/background.dart. The databases are in the container that
/// the app shares with the notification extension, and the system ends an app
/// that it suspends while it writes there (docs/adr/0018).
@MainActor enum BackgroundChannel {
  private static var channel: FlutterMethodChannel?

  static func register(with messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "org.usir.app/background", binaryMessenger: messenger)
    // With a queue this would run a moment later, and by then the app may be
    // suspended.
    _ = NotificationCenter.default.addObserver(
      forName: UIScene.didEnterBackgroundNotification, object: nil, queue: nil
    ) { _ in
      MainActor.assumeIsolated { hasLeftTheScreen() }
    }
  }

  private static func hasLeftTheScreen() {
    let stay = Stay()
    channel?.invokeMethod("rest", arguments: nil) { _ in stay.end() }
  }
}

/// The half minute that the system gives the app after it has left the screen.
@MainActor private final class Stay {
  private var task = UIBackgroundTaskIdentifier.invalid

  init() {
    // An app that does not say in time that it is done is ended.
    task = UIApplication.shared.beginBackgroundTask(withName: "rest") { self.end() }
  }

  func end() {
    if task == .invalid { return }
    UIApplication.shared.endBackgroundTask(task)
    task = .invalid
  }
}
