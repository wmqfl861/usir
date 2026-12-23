// SPDX-License-Identifier: AGPL-3.0-only

import Foundation

/// The files that the app and its notification extension share. They are two
/// processes with a sandbox each, and only the container of the app group is
/// in both (`app/ios/Runner/Runner.entitlements`).
enum SharedStorage {
  static let group = "group.org.usir.app"

  /// The directory of the core library's data, which exists on return. No
  /// backup of the phone holds it, neither in iCloud nor on a computer: the
  /// keys stay in the keychain of this phone, and moving to a new one is a
  /// function of the app.
  static func dataDirectory() throws -> URL {
    let files = FileManager.default
    guard let container = files.containerURL(forSecurityApplicationGroupIdentifier: group) else {
      throw StorageError(description: "no container for \(group)")
    }
    var directory = container.appendingPathComponent("core", isDirectory: true)
    try files.createDirectory(at: directory, withIntermediateDirectories: true)
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try directory.setResourceValues(values)

    // Asks the file system, not the URL, which remembers what was set.
    let written = try URL(fileURLWithPath: directory.path, isDirectory: true)
      .resourceValues(forKeys: [.isExcludedFromBackupKey])
    guard written.isExcludedFromBackup == true else {
      throw StorageError(description: "the data directory is not kept out of backups")
    }
    return directory
  }
}

struct StorageError: LocalizedError {
  let description: String
  var errorDescription: String? { description }
}
