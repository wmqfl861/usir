// SPDX-License-Identifier: AGPL-3.0-only

import AuthenticationServices
import Flutter
import UIKit

/// Apple's own dialog for logging in. It is asked for nothing but who the user
/// is to this app: neither for their name nor for their email address.
@MainActor
final class AppleLogin: NSObject, ASAuthorizationControllerDelegate,
  ASAuthorizationControllerPresentationContextProviding
{
  static let shared = AppleLogin()

  /// The dialog and who waits for its answer, while it is open.
  private var dialog: ASAuthorizationController?
  private var result: FlutterResult?

  /// Gives a token that has `nonce` in it as it is. "closed" when the user
  /// closed the dialog, and "none" when it does not work here, whatever the
  /// reason: there is Apple's page in the browser as well.
  func show(nonce: String, _ result: @escaping FlutterResult) {
    guard dialog == nil else { return result("closed") }
    let request = ASAuthorizationAppleIDProvider().createRequest()
    request.nonce = nonce
    let dialog = ASAuthorizationController(authorizationRequests: [request])
    dialog.delegate = self
    dialog.presentationContextProvider = self
    self.dialog = dialog
    self.result = result
    dialog.performRequests()
  }

  func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
    UIApplication.shared.topPage?.view.window ?? ASPresentationAnchor()
  }

  func authorizationController(
    controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization
  ) {
    let token = (authorization.credential as? ASAuthorizationAppleIDCredential)?.identityToken
    if let token = token.flatMap({ String(data: $0, encoding: .utf8) }) {
      answer(["token": token])
    } else {
      answer("none")
    }
  }

  func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
    // Without an Apple account on the phone it has another error, also when
    // the user has closed what the system says about that.
    answer((error as? ASAuthorizationError)?.code == .canceled ? "closed" : "none")
  }

  private func answer(_ answer: Any) {
    result?(answer)
    dialog = nil
    result = nil
  }
}
