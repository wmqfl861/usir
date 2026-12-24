// SPDX-License-Identifier: AGPL-3.0-only

import AVFoundation
import Flutter
import UIKit

/// The camera for the pages that scan QR codes, on while Dart listens; the
/// Dart half is app/lib/platform/phone_camera.dart. Flutter calls it on the
/// main thread.
final class CameraChannel: NSObject, FlutterStreamHandler {
  private let textures: FlutterTextureRegistry
  private var events: FlutterEventSink?
  private var camera: Camera?

  private init(_ textures: FlutterTextureRegistry) {
    self.textures = textures
  }

  static func register(with messenger: FlutterBinaryMessenger, textures: FlutterTextureRegistry) {
    let channel = CameraChannel(textures)
    FlutterEventChannel(name: "org.usir.app/camera/events", binaryMessenger: messenger).setStreamHandler(channel)
    FlutterMethodChannel(name: "org.usir.app/camera", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        guard call.method == "look" else { return result(FlutterMethodNotImplemented) }
        channel.camera?.look(call.arguments as? Bool ?? true)
        result(nil)
      }
  }

  /// iOS asks the user once and then never again, so it does not matter
  /// whether Dart would have it ask.
  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    self.events = events
    let camera = Camera(textures) { events($0) }
    self.camera = camera
    guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back) else {
      events(["what": "missing"])
      return nil
    }
    // Answers at once when the user has decided before.
    AVCaptureDevice.requestAccess(for: .video) { isAllowed in
      DispatchQueue.main.async { [weak self] in
        guard let self, self.camera === camera else { return }
        if isAllowed { camera.start(device) } else { events(["what": "notAllowed"]) }
      }
    }
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    camera?.stop()
    camera = nil
    events = nil
    return nil
  }
}
