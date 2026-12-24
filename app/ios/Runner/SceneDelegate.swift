// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  override func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions
  ) {
    super.scene(scene, willConnectTo: session, options: connectionOptions)
    if let scene = scene as? UIWindowScene { ScreenCover.shared.start(in: scene) }
    connectionOptions.urlContexts.map(\.url).forEach(LinksChannel.shared.open)
    connectionOptions.userActivities.forEach(open)
  }

  override func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
    super.scene(scene, openURLContexts: URLContexts)
    URLContexts.map(\.url).forEach(LinksChannel.shared.open)
  }

  override func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
    super.scene(scene, continue: userActivity)
    open(userActivity)
  }

  /// A link to the website that the system gives to the app and not to the
  /// browser: `Runner.entitlements` names the domain, and the website says
  /// which app may have which links.
  private func open(_ activity: NSUserActivity) {
    guard activity.activityType == NSUserActivityTypeBrowsingWeb, let url = activity.webpageURL else { return }
    LinksChannel.shared.open(url)
  }

  override func sceneDidBecomeActive(_ scene: UIScene) {
    super.sceneDidBecomeActive(scene)
    ScreenCover.shared.enter(.active)
    PushChannel.shared.didBecomeActive()
  }

  override func sceneWillResignActive(_ scene: UIScene) {
    super.sceneWillResignActive(scene)
    ScreenCover.shared.enter(.inactive)
  }

  override func sceneDidEnterBackground(_ scene: UIScene) {
    super.sceneDidEnterBackground(scene)
    ScreenCover.shared.enter(.background)
  }

  override func sceneWillEnterForeground(_ scene: UIScene) {
    super.sceneWillEnterForeground(scene)
    ScreenCover.shared.enter(.inactive)
  }
}
