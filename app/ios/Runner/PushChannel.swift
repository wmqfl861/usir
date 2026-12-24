// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit
import UserNotifications

/// Tells Dart what the system says about pushes, and asks the system for what
/// Dart wants; the Dart half is app/lib/platform/push.dart. Everything here
/// happens on the main thread.
///
/// A push says only in which room which message came. While the app is not in
/// front the system shows the notification by itself, once NotificationService
/// is done with it.
@MainActor
final class PushChannel: NSObject {
  static let shared = PushChannel()

  /// For Dart to say whether the user needs to see a notification. Without an
  /// answer they do.
  private static let patience: UInt64 = 5_000_000_000

  /// What Dart gets as soon as it listens.
  private var waiting: [[String: Any]] = []
  private var events: FlutterEventSink?

  /// Notifications that came while the app is in front, until Dart has
  /// answered.
  private var undecided: [(room: String, event: String, show: (Bool) -> Void)] = []

  func register(with messenger: FlutterBinaryMessenger) {
    FlutterMethodChannel(name: "org.usir.app/push", binaryMessenger: messenger)
      .setMethodCallHandler { [self] call, result in answer(call, result) }
    FlutterEventChannel(name: "org.usir.app/push/events", binaryMessenger: messenger).setStreamHandler(self)
  }

  /// The app's delegate: this phone's address at Apple's push service.
  func didRegister(as token: Data) {
    tell("token", ["token": FlutterStandardTypedData(bytes: token), "sandbox": Self.usesSandbox])
  }

  /// The app's delegate: there is none, for instance without a network.
  func didFailToRegister() {
    tell("none")
  }

  private func answer(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "allowed":
      UNUserNotificationCenter.current().getNotificationSettings { settings in
        let allowed = settings.authorizationStatus == .authorized
        DispatchQueue.main.async { result(allowed) }
      }
    case "allow":
      // The system asks the user once, and later only says what they chose.
      UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { allowed, _ in
        DispatchQueue.main.async { result(allowed) }
      }
    case "ways":
      // Apple's push service is the only one: there is nothing to choose.
      result(["possible": [String]()])
    case "register":
      UIApplication.shared.registerForRemoteNotifications()
      result(nil)
    case "unregister":
      UIApplication.shared.unregisterForRemoteNotifications()
      result(nil)
    case "answer":
      let values = call.arguments as? [String: Any] ?? [:]
      decide(values["room"] as? String, values["event"] as? String, show: values["show"] as? Bool ?? true)
      result(nil)
    case "badge":
      setBadge(call.arguments as? Int ?? 0)
      result(nil)
    case "shown":
      UNUserNotificationCenter.current().getDeliveredNotifications { shown in
        let rooms = Set(shown.map(\.request.room))
        DispatchQueue.main.async { result(Array(rooms)) }
      }
    case "remove":
      remove(about: call.arguments as? [String] ?? [])
      result(nil)
    case "openSettings":
      openSettings()
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// The number on the app's icon.
  private func setBadge(_ number: Int) {
    if #available(iOS 16, *) {
      UNUserNotificationCenter.current().setBadgeCount(number)
    } else {
      UIApplication.shared.applicationIconBadgeNumber = number
    }
  }

  /// Takes away the notifications about `rooms`.
  private func remove(about rooms: [String]) {
    let center = UNUserNotificationCenter.current()
    center.getDeliveredNotifications { shown in
      let about = shown.map(\.request).filter { rooms.contains($0.room) }
      center.removeDeliveredNotifications(withIdentifiers: about.map(\.identifier))
    }
  }

  /// Where the user allows the app to show notifications. Before iOS 16 that
  /// is one step further.
  private func openSettings() {
    var page = UIApplication.openSettingsURLString
    if #available(iOS 16, *) { page = UIApplication.openNotificationSettingsURLString }
    UIApplication.shared.open(URL(string: page)!)
  }

  private func tell(_ what: String, _ more: [String: Any] = [:]) {
    waiting.append(more.merging(["what": what]) { $1 })
    send()
  }

  private func send() {
    guard let events else { return }
    while !waiting.isEmpty { events(waiting.removeFirst()) }
  }

  /// Has Dart decide about a notification that came while the app is in front.
  private func ask(about event: String, in room: String, show: @escaping (Bool) -> Void) {
    guard events != nil else { return show(true) }
    undecided.append((room, event, show))
    tell("signal", ["room": room, "event": event])
    Task {
      try? await Task.sleep(nanoseconds: Self.patience)
      decide(room, event, show: true)
    }
  }

  /// Only the first answer counts.
  private func decide(_ room: String?, _ event: String?, show: Bool) {
    guard let index = undecided.firstIndex(where: { $0.room == room && $0.event == event }) else { return }
    undecided.remove(at: index).show(show)
  }

  /// Whether the app gets its tokens from Apple's sandbox. Those that a
  /// developer installs do, and the profile that comes with them says so. An
  /// app from the App Store has no profile.
  private static let usesSandbox: Bool = {
    #if targetEnvironment(simulator)
      return true
    #else
      guard let file = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
        let signed = try? Data(contentsOf: file),
        let start = signed.range(of: Data("<?xml".utf8)), let end = signed.range(of: Data("</plist>".utf8)),
        start.lowerBound < end.upperBound,
        let profile = try? PropertyListSerialization.propertyList(
          from: signed[start.lowerBound..<end.upperBound], format: nil) as? [String: Any],
        let entitlements = profile["Entitlements"] as? [String: Any]
      else { return false }
      return entitlements["aps-environment"] as? String == "development"
    #endif
  }()
}

extension UNNotificationRequest {
  /// The room that it is about: every push names one.
  fileprivate var room: String { content.userInfo["room_id"] as? String ?? "" }
}

extension PushChannel: @preconcurrency FlutterStreamHandler {
  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    self.events = events
    send()
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    events = nil
    return nil
  }
}

extension PushChannel: UNUserNotificationCenterDelegate {
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    // The app itself says what number is on its icon.
    let shown: UNNotificationPresentationOptions = [.banner, .list, .sound]
    let push = notification.request.content.userInfo
    // NotificationService has looked at it before.
    if push["is_news"] as? Bool == false { return done([]) }
    guard let room = push["room_id"] as? String, let event = push["event_id"] as? String else { return done(shown) }
    DispatchQueue.main.async { [self] in
      ask(about: event, in: room) { done($0 ? shown : []) }
    }
  }

  /// The user has tapped a notification, which can also have started the app.
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler done: @escaping () -> Void
  ) {
    let room = response.notification.request.content.userInfo["room_id"] as? String
    DispatchQueue.main.async { [self] in
      if let room { tell("tapped", ["room": room]) }
      done()
    }
  }
}
