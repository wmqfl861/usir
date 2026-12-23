import UIKit
import UserNotifications

@main
class AppDelegate: UIResponder, UIApplicationDelegate {
  var window: UIWindow?

  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    window = UIWindow(frame: UIScreen.main.bounds)
    window?.rootViewController = UIViewController()
    window?.makeKeyAndVisible()
    _ = UNUserNotificationCenter.current()
    ProbeListClasses()
    ProbeStartExtension("org.usir.probe.Service", ["room_id": "!room:example.org", "event_id": "$event"])
    return true
  }
}
