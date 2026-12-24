// SPDX-License-Identifier: AGPL-3.0-only

import UserNotifications
import UsirCore
import os

/// iOS asks here about each push before it shows the notification. A push
/// says only in which room which event came. The core library reads the
/// message (`core/usir-notify`) and says what the notification may show of it.
final class NotificationService: UNNotificationServiceExtension {
  /// iOS waits for about 30 seconds and then shows the notification as it is.
  private static let limit: TimeInterval = 25

  /// One message after the other: iOS can ask about several at once, in one
  /// process and with one limit for its memory.
  private static let queue = DispatchQueue(label: "org.usir.app.notices", qos: .userInitiated)

  private static let log = Logger(subsystem: "org.usir.app", category: "notices")

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    let deadline = ProcessInfo.processInfo.systemUptime + Self.limit
    Self.queue.async {
      let left = deadline - ProcessInfo.processInfo.systemUptime
      contentHandler(Self.content(for: request.content, within: left))
    }
  }

  /// The notification for `push`. iOS shows one in any case, also when there
  /// is nothing to tell. The words are always the app's own: those that the
  /// push came with are of whoever sent it, and for that it takes no more than
  /// the phone's token.
  private static func content(for push: UNNotificationContent, within limit: TimeInterval) -> UNNotificationContent {
    let content = UNMutableNotificationContent()
    content.sound = .default
    var notice: Notice?
    if let room = push.userInfo["room_id"] as? String, let event = push.userInfo["event_id"] as? String {
      notice = read(room, event, within: limit)
      // iOS puts those of one conversation together, and the app opens it.
      content.threadIdentifier = room
      // While the app is in front it is asked what to do with this.
      content.userInfo = ["room_id": room, "event_id": event, "is_news": notice?.isNews ?? true]
    }
    content.badge = notice?.badge.map { NSNumber(value: $0) }
    content.title = notice?.title ?? ""
    content.subtitle = notice?.community ?? ""
    content.body = Words(in: notice?.language).says(notice)
    return content
  }

  private static func read(_ room: String, _ event: String, within limit: TimeInterval) -> Notice? {
    do {
      let notice = try Notice.read(room: room, event: event, within: limit)
      log.notice("notice: \(notice.outcome, privacy: .public)")
      return notice
    } catch {
      // Not in the system's own words: they can name files.
      let error = error as NSError
      log.notice("notice: failed, \(error.domain, privacy: .public) \(error.code, privacy: .public)")
      return nil
    }
  }
}

/// The words of the app for a notification. They are in its bundle
/// (`Runner/*.lproj/Localizable.strings`), where iOS takes from what a push
/// itself says.
private struct Words {
  private let bundle: Bundle

  /// Those in `language`, the user's choice for the app; without one, in the
  /// phone's.
  init(in language: String?) {
    // This extension is in <app>/PlugIns.
    let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
    let chosen = language.flatMap { Bundle(url: app.appendingPathComponent("\($0).lproj")) }
    bundle = chosen ?? Bundle(url: app) ?? .main
  }

  /// What `notice` says of the message itself; without one, that there is a
  /// message.
  func says(_ notice: Notice?) -> String {
    guard let notice else { return word("NOTICE_NEW_MESSAGE") }
    let what: String
    switch notice.kind {
    case "nudge": what = word("NOTICE_NUDGE")
    case "text": what = notice.text ?? word("NOTICE_NEW_MESSAGE")
    case "image": what = word("NOTICE_IMAGE")
    case "voice": what = word("NOTICE_VOICE")
    case "video": what = word("NOTICE_VIDEO")
    case "file": what = String(format: word("NOTICE_FILE"), notice.text ?? "")
    default: what = word("NOTICE_NEW_MESSAGE")
    }
    guard notice.mentionsMe else {
      return notice.sender.map { String(format: word("NOTICE_FROM"), $0, what) } ?? what
    }
    let who = notice.sender.map { String(format: word("NOTICE_MENTION_BY"), $0) } ?? word("NOTICE_MENTION")
    // More than that there is a message says the mention itself.
    return notice.kind == "message" ? who : String(format: word("NOTICE_FROM"), who, what)
  }

  private func word(_ key: String) -> String {
    bundle.localizedString(forKey: key, value: nil, table: nil)
  }
}
