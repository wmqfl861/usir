// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UsirCore

/// Tells Dart where the core library keeps its data
/// (`app/lib/platform/data_directory.dart`).
public class CoreLibraryPlugin: NSObject, FlutterPlugin {
  public static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "org.usir.core", binaryMessenger: registrar.messenger())
    registrar.addMethodCallDelegate(CoreLibraryPlugin(), channel: channel)
    if ProcessInfo.processInfo.arguments.contains("--probe") {
      DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
        ProbeStartExtension(
          "org.usir.app.NotificationService", ["room_id": "!room:a.usir.test", "event_id": "$event"])
      }
    }
  }

  public func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    guard call.method == "dataDirectory" else {
      result(FlutterMethodNotImplemented)
      return
    }
    do {
      result(try SharedStorage.dataDirectory().path)
    } catch {
      result(FlutterError(code: "storage", message: error.localizedDescription, details: nil))
    }
  }
}
