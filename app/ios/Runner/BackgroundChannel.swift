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
    // The core library is done after about a quarter of a minute, unless the
    // phone is so busy that the app hears late what time it is.
    let stay = Stay { stay in
      channel?.invokeMethod("restAtOnce", arguments: nil) { _ in stay.end() }
    }
    channel?.invokeMethod("rest", arguments: nil) { _ in stay.end() }
  }
}

/// The half minute that the system gives the app after it has left the screen.
@MainActor private final class Stay {
  private var task = UIBackgroundTaskIdentifier.invalid

  /// `isNearlyOver` is called about four seconds before the time is over. The
  /// system ends an app that has not said by then that it is done, so this
  /// says so in any case.
  init(isNearlyOver: @escaping @MainActor (Stay) -> Void) {
    task = UIApplication.shared.beginBackgroundTask(withName: "rest") {
      isNearlyOver(self)
      // Less than four seconds when even this has come late.
      let left = UIApplication.shared.backgroundTimeRemaining
      DispatchQueue.main.asyncAfter(deadline: .now() + min(max(left - 1, 1), 5)) { self.end() }
    }
  }

  func end() {
    if task == .invalid { return }
    UIApplication.shared.endBackgroundTask(task)
    task = .invalid
  }
}
