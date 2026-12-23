// SPDX-License-Identifier: AGPL-3.0-only

import UserNotifications
import UsirCore
import os

func footprint(_ mark: String) {
  var info = task_vm_info_data_t()
  var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
  let status = withUnsafeMutablePointer(to: &info) {
    $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
      task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
    }
  }
  NSLog(
    "PROBE extension, %@: footprint %llu KB, peak %lld KB, available %ld KB, status %d", mark,
    info.phys_footprint / 1024, info.ledger_phys_footprint_peak / 1024, os_proc_available_memory() / 1024, status)
}

/// iOS asks here about each push before it shows the notification. A push
/// says only in which room which event came, and its text is the same for
/// every message.
///
/// The notification keeps that text for now, and the log says how far reading
/// the message got. What more a notification may show comes with the login
/// that the core library needs for it (`core/usir-notify`).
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
    footprint("asked")
    let deadline = ProcessInfo.processInfo.systemUptime + Self.limit
    Self.queue.async {
      let left = deadline - ProcessInfo.processInfo.systemUptime
      let outcome = Self.read(request.content.userInfo, within: left)
      footprint("read")
      Self.log.notice("notice: \(outcome, privacy: .public)")
      contentHandler(request.content)
    }
  }

  private static func read(_ push: [AnyHashable: Any], within limit: TimeInterval) -> String {
    guard let room = push["room_id"] as? String, let event = push["event_id"] as? String else {
      return "the push names no message"
    }
    do {
      return try Notice.read(room: room, event: event, within: limit).outcome
    } catch {
      return "failed, \(error.localizedDescription)"
    }
  }
}
