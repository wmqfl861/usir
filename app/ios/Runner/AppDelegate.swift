// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit
import UserNotifications

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    // Later the system no longer tells of the notification that started the app.
    UNUserNotificationCenter.current().delegate = PushChannel.shared
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  override func application(
    _ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    PushChannel.shared.didRegister(as: deviceToken)
  }

  override func application(
    _ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    PushChannel.shared.didFailToRegister()
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let registrar = engineBridge.applicationRegistrar
    let messenger = registrar.messenger()
    CoreChannel.register(with: messenger)
    PhoneChannel.register(with: messenger)
    SystemChannel.register(with: messenger)
    LinksChannel.shared.register(with: messenger)
    NetworkChannel.register(with: messenger)
    BackgroundChannel.register(with: messenger)
    CameraChannel.register(with: messenger, textures: registrar.textures())
    VoiceChannel.register(with: messenger)
    PushChannel.shared.register(with: messenger)
  }
}
