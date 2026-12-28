// SPDX-License-Identifier: AGPL-3.0-only

import AuthenticationServices
import Flutter
@preconcurrency import LocalAuthentication
import UIKit
import UniformTypeIdentifiers

/// What the phone does for the app's pages; the Dart half is
/// app/lib/platform/phone_services.dart. Flutter calls it on the main thread.
@MainActor
final class SystemChannel: NSObject, ASWebAuthenticationPresentationContextProviding {
  private static let shared = SystemChannel()

  /// While it is open.
  private var loginPage: ASWebAuthenticationSession?

  static func register(with messenger: FlutterBinaryMessenger) {
    FlutterMethodChannel(name: "org.usir.app/system", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in shared.answer(call, result) }
  }

  private func answer(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let text = call.arguments as? String ?? ""
    let isOn = call.arguments as? Bool ?? false
    let values = call.arguments as? [String: Any] ?? [:]
    let file = { (name: String) in URL(fileURLWithPath: values[name] as? String ?? "") }
    switch call.method {
    case "openInBrowser":
      guard let page = Self.webPage(text) else { return result(false) }
      UIApplication.shared.open(page) { result($0) }
    case "logInToApple":
      AppleLogin.shared.show(nonce: text, result)
    case "openLoginPage":
      openLoginPage(values["url"] as? String ?? "", result)
    case "openAppSettings":
      UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!) { result($0) }
    case "hideScreen":
      ScreenCover.shared.hidesScreen = isOn
      result(nil)
    case "hideInRecentApps":
      ScreenCover.shared.hidesInRecentApps = isOn
      result(nil)
    case "confirmOwner":
      confirmOwner(because: text, result)
    case "copySecret":
      copySecret(text)
      result(nil)
    case "pickFile":
      FileDialogs.shared.pick(to: file("to"), limit: values["limit"] as? Int, result: result)
    case "pickPicture":
      FileDialogs.shared.pickPicture(limit: values["limit"] as? Int ?? 0, result: result)
    case "pickPictures":
      let copies = (values["to"] as? [String] ?? []).map(URL.init(fileURLWithPath:))
      FileDialogs.shared.pickPictures(to: copies, result: result)
    case "keepFile":
      FileDialogs.shared.keep(file("path"), name: values["name"] as? String ?? "", result: result)
    case "savePicture":
      PhotoLibrary.add(file("path"), name: values["name"] as? String ?? "", result: result)
    case "openFile":
      FilePreview.shared.open(URL(fileURLWithPath: text))
      result(true)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// Only web pages: other addresses would let whoever wrote them start any
  /// app.
  private static func webPage(_ url: String) -> URL? {
    guard let page = URL(string: url), ["https", "http"].contains(page.scheme?.lowercased()) else { return nil }
    return page
  }

  /// In a page of Safari over the app, which hands the answer to nobody else.
  private func openLoginPage(_ url: String, _ result: @escaping FlutterResult) {
    guard let page = Self.webPage(url) else { return result("noBrowser") }
    guard loginPage == nil else { return result("closed") }
    let session = ASWebAuthenticationSession(url: page, callbackURLScheme: "usir") { answer, error in
      DispatchQueue.main.async { [self] in
        guard loginPage != nil else { return }
        loginPage = nil
        if let answer {
          LinksChannel.shared.open(answer)
          result("opened")
        } else {
          let isClosed = (error as? ASWebAuthenticationSessionError)?.code == .canceledLogin
          result(isClosed ? "closed" : "noBrowser")
        }
      }
    }
    session.presentationContextProvider = self
    loginPage = session
    if session.start() { return }
    loginPage = nil
    result("noBrowser")
  }

  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    UIApplication.shared.topPage?.view.window ?? ASPresentationAnchor()
  }

  private func confirmOwner(because reason: String, _ result: @escaping FlutterResult) {
    ScreenCover.shared.willAskOwner()
    let context = LAContext()
    context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { isOwner, error in
      DispatchQueue.main.async {
        ScreenCover.shared.didAskOwner()
        let hasNoLock = (error as? LAError)?.code == .passcodeNotSet
        result(isOwner ? "confirmed" : hasNoLock ? "noScreenLock" : "closed")
        // The dialog closes with its context.
        context.invalidate()
      }
    }
  }

  /// Stays on this phone, for as long as it takes to open a password manager.
  private func copySecret(_ text: String) {
    UIPasteboard.general.setItems(
      [[UTType.utf8PlainText.identifier: text]],
      options: [.localOnly: true, .expirationDate: Date(timeIntervalSinceNow: 5 * 60)])
  }
}
