import UIKit
import UserNotifications

@main
class AppDelegate: UIResponder, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  var window: UIWindow?

  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    window = UIWindow(frame: UIScreen.main.bounds)
    window?.rootViewController = UIViewController()
    window?.makeKeyAndVisible()
    let center = UNUserNotificationCenter.current()
    center.delegate = self
    center.requestAuthorization(options: [.alert, .sound, .badge, .provisional]) { granted, error in
      NSLog("PROBE authorization %d %@", granted ? 1 : 0, String(describing: error))
      center.getNotificationSettings { settings in
        NSLog("PROBE settings %ld", settings.authorizationStatus.rawValue)
      }
    }
    application.registerForRemoteNotifications()
    Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { _ in
      center.getDeliveredNotifications { delivered in
        NSLog("PROBE delivered %@", delivered.map(\.request.content.title).joined(separator: " | "))
      }
    }
    return true
  }

  func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
    NSLog("PROBE token of %ld bytes", token.count)
  }

  func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
    NSLog("PROBE no token: %@", String(describing: error))
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    NSLog("PROBE presented: %@", notification.request.content.title)
    completionHandler([.banner, .list])
  }
}
