// SPDX-License-Identifier: AGPL-3.0-only

import Foundation
import Security

/// What the app and its notification extension share. They are two processes
/// with a sandbox each, and only the app group is in both (the entitlements
/// of the two in `app/ios/`).
public enum SharedStorage {
  static let group = "group.\(UsirConstants.appId)"

  /// The directory of the core library's data, which exists on return; for
  /// the app. No backup of the phone holds it, neither in iCloud nor on a
  /// computer: the keys stay in the keychain of this phone, and moving to a
  /// new one is a function of the app.
  public static func dataDirectory() throws -> URL {
    var directory = try location()
    if try make(directory) {
      do {
        try forgetSecrets()
      } catch {
        // The next start is to try again.
        try? FileManager.default.removeItem(at: directory)
        throw error
      }
    }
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

  /// Where that directory is, whether or not the app has made it. Enough for
  /// the notification extension, which changes nothing.
  static func location() throws -> URL {
    let files = FileManager.default
    guard let container = files.containerURL(forSecurityApplicationGroupIdentifier: group) else {
      throw StorageError(description: "no container for \(group)")
    }
    return container.appendingPathComponent("core", isDirectory: true)
  }

  /// Makes the directory; false if it is there. Does not look first whether it
  /// is: a wrong "no" would cost the keys of an archive.
  private static func make(_ directory: URL) throws -> Bool {
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
      return true
    } catch CocoaError.fileWriteFileExists {
      return false
    }
  }

  /// Deletes the core library's secrets (`core/usir-platform/src/ios.rs`) that
  /// an earlier installation left behind. iOS deletes the files of an app
  /// together with the app, but keeps its keychain items for the next
  /// installation. The app says that nothing is left (R04-14), and the key
  /// identity of the phone's last owner must not turn up in a new one.
  private static func forgetSecrets() throws {
    let all: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: "org.usir.core",
      kSecAttrAccessGroup: group,
    ]
    let status = SecItemDelete(all as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw StorageError(description: "the secrets of an earlier installation: \(status)")
    }
  }
}

struct StorageError: LocalizedError {
  let description: String
  var errorDescription: String? { description }
}
