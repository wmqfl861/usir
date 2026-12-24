// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UsirCore

/// Tells Dart where the core library keeps its data
/// (`app/lib/platform/data_directory.dart`).
enum CoreChannel {
  static func register(with messenger: FlutterBinaryMessenger) {
    FlutterMethodChannel(name: "org.usir.core", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        guard call.method == "dataDirectory" else { return result(FlutterMethodNotImplemented) }
        do {
          result(try SharedStorage.dataDirectory().path)
        } catch {
          result(FlutterError(code: "storage", message: error.localizedDescription, details: nil))
        }
      }
  }
}
