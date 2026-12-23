// SPDX-License-Identifier: AGPL-3.0-only

import Foundation

/// What the notification for a push says.
public struct Notice: Decodable {
  /// How far reading the message got, for logs: it says nothing about the
  /// message.
  public let outcome: String

  /// Reads the message that a push names. The core library does it
  /// (`core/usir-notify`), whether or not the app is open. Blocks the calling
  /// thread for `limit` seconds at most.
  public static func read(room: String, event: String, within limit: TimeInterval) throws -> Notice {
    let limit = UInt32(max(0, limit) * 1000)
    let answer = usir_notice(try SharedStorage.location().path, room, event, limit)
    defer { usir_notice_free(answer) }
    return try JSONDecoder().decode(Notice.self, from: Data(String(cString: answer).utf8))
  }
}
