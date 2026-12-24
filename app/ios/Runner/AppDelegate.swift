// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let registrar = engineBridge.applicationRegistrar
    let messenger = registrar.messenger()
    PhoneChannel.register(with: messenger)
    SystemChannel.register(with: messenger)
    LinksChannel.shared.register(with: messenger)
    NetworkChannel.register(with: messenger)
    CameraChannel.register(with: messenger, textures: registrar.textures())
    VoiceChannel.register(with: messenger)
  }
}
