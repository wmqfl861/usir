// SPDX-License-Identifier: AGPL-3.0-only

import Foundation
import Security

/// What the app and its notification extension share. They are two processes
/// with a sandbox each, and only the app group is in both (the entitlements
/// of the two in `app/ios/`).
public enum SharedStorage {
  static let group = "group.\(UsirConstants.appId)"

  /// The directory of the core library's data, which exists on return. Only for
  /// the app: the extension has a container of its own without the mark below,
  /// and would delete everything.
  ///
  /// No backup of the phone holds it, neither in iCloud nor on a computer: the
  /// keys stay in the keychain of this phone, and moving to a new one is a
  /// function of the app.
  ///
  /// When only the directory is missing, iOS has lost the group's container:
  /// some users of iOS 26 have seen that after the update of an app
  /// (https://developer.apple.com/forums/thread/821222). The messages are gone
  /// then, but not the secrets: with the key identity, which may be among
  /// them, the user can go on with the account.
  public static func dataDirectory() throws -> URL {
    let files = FileManager.default
    var directory = try location()
    let mark = try markOfInstallation()
    if try !isThere(mark) {
      // The app is new on this phone. A few iPhones have kept the group's container
      // of an app that was deleted (https://developer.apple.com/forums/thread/720458).
      if try isThere(directory) { try files.removeItem(at: directory) }
      try forgetSecrets()
      // Last: when any of this fails, the next start does all of it again.
      try files.createDirectory(at: mark, withIntermediateDirectories: true)
    }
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

  /// Where that directory is, whether or not the app has made it. Enough for
  /// the notification extension, which changes nothing.
  static func location() throws -> URL {
    let files = FileManager.default
    guard let container = files.containerURL(forSecurityApplicationGroupIdentifier: group) else {
      throw StorageError(description: "no container for \(group)")
    }
    return container.appendingPathComponent("core", isDirectory: true)
  }

  /// What is there as long as the app is installed: a directory in the app's
  /// own container, which goes with the app. Backups of the phone have it. After
  /// one is restored on the same phone, its keychain has the secrets again, and
  /// the user can go on with their key identity as well.
  private static func markOfInstallation() throws -> URL {
    try FileManager.default
      .url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: false)
      .appendingPathComponent("installed", isDirectory: true)
  }

  /// Fails unless the file system says yes or no: a wrong "no" would cost the
  /// user the account.
  private static func isThere(_ directory: URL) throws -> Bool {
    var status = stat()
    if lstat(directory.path, &status) == 0 { return true }
    guard errno == ENOENT else {
      throw StorageError(description: "whether \(directory.lastPathComponent) is there: \(errno)")
    }
    return false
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
