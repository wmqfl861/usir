// SPDX-License-Identifier: AGPL-3.0-only

import Foundation

/// What the notification for a message says. The core library finds it out
/// (`core/usir-notify/src/notice.rs`): what it does not know, or what the user
/// does not want to see there, is nil, and so is everything about a message
/// that is no news for them. All but `outcome` is private and stays out of the
/// logs.
public struct Notice: Decodable {
  /// How far reading the message got, for logs: it says nothing about the
  /// message.
  public let outcome: String

  /// Whether the user is to hear of the message at all.
  public let isNews: Bool

  /// The number of unread messages for the app's icon; nil when it stays as it
  /// is.
  public let badge: Int?

  /// The language that the user has chosen for the app, as a tag; nil follows
  /// the phone.
  public let language: String?

  /// The name of the conversation.
  public let title: String?

  /// The name of the community that it belongs to.
  public let community: String?

  /// Who wrote the message, where `title` does not say it.
  public let sender: String?

  /// Whether the message mentions the user.
  public let mentionsMe: Bool

  /// What came: `message`, `nudge`, `text`, `image`, `voice`, `video` or
  /// `file`.
  public let kind: String

  /// How a text begins, or the name of a file.
  public let text: String?

  /// Reads the message that a push names. The core library does it, whether or
  /// not the app is open. Blocks the calling thread for `limit` seconds at
  /// most.
  public static func read(room: String, event: String, within limit: TimeInterval) throws -> Notice {
    let limit = UInt32(max(0, limit) * 1000)
    let answer = usir_notice(try SharedStorage.location().path, room, event, limit)
    defer { usir_notice_free(answer) }
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try decoder.decode(Notice.self, from: Data(String(cString: answer).utf8))
  }
}
