// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit

/// What the phone does for the app's pages; the Dart half is
/// app/lib/platform/phone.dart. Flutter calls it on the main thread, which is
/// where UIKit wants to be called.
@MainActor
enum PhoneChannel {
  static func register(with messenger: FlutterBinaryMessenger) {
    FlutterMethodChannel(name: "org.usir.app/phone", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        switch call.method {
        case "model":
          result(model())
        case "keyInHardware":
          // iOS does not say.
          result(nil)
        case "sinceStart":
          result(sinceStart())
        case "keepScreenOn":
          UIApplication.shared.isIdleTimerDisabled = call.arguments as? Bool ?? false
          result(nil)
        case "share":
          share(URL(fileURLWithPath: call.arguments as? String ?? ""))
          result(nil)
        default:
          result(FlutterMethodNotImplemented)
        }
      }
  }

  private static func model() -> [String: String] {
    var names = utsname()
    uname(&names)
    return [
      "model": text(&names.machine),
      "system": "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)",
      "kernel": text(&names.release),
    ]
  }

  /// The text in one of the arrays of characters of C.
  private static func text<Characters>(_ characters: inout Characters) -> String {
    withUnsafeBytes(of: &characters) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
  }

  /// In milliseconds; nil when iOS started the app before the user opened it.
  private static func sinceStart() -> Int? {
    guard ProcessInfo.processInfo.environment["ActivePrewarm"] != "1" else { return nil }
    var name = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
    var process = kinfo_proc()
    var size = MemoryLayout<kinfo_proc>.size
    guard sysctl(&name, UInt32(name.count), &process, &size, nil, 0) == 0 else { return nil }
    let start = process.kp_proc.p_starttime
    let started = Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000
    return Int((Date().timeIntervalSince1970 - started) * 1000)
  }

  /// `done` is called once the user has handed on the file or closed the
  /// sheet.
  static func share(_ file: URL, done: @escaping () -> Void = {}) {
    guard let page = UIApplication.shared.topPage else { return done() }
    let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
    sheet.completionWithItemsHandler = { _, _, _, _ in done() }
    // An iPad shows it as a bubble, which has to point somewhere.
    sheet.popoverPresentationController?.sourceView = page.view
    sheet.popoverPresentationController?.sourceRect = CGRect(
      x: page.view.bounds.midX, y: page.view.bounds.midY, width: 0, height: 0)
    page.present(sheet, animated: true)
  }
}
