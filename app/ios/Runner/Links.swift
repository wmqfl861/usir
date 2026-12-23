// SPDX-License-Identifier: AGPL-3.0-only

import Flutter

/// Hands the links that open the app to the shell, each once:
/// `SystemServices.openedLinks` in Dart. What comes before anybody listens
/// waits.
final class LinksChannel: NSObject, FlutterStreamHandler {
  static let shared = LinksChannel()

  private var waiting: [String] = []
  private var events: FlutterEventSink?

  func register(with messenger: FlutterBinaryMessenger) {
    FlutterEventChannel(name: "org.usir.app/links", binaryMessenger: messenger).setStreamHandler(self)
  }

  func open(_ link: URL) {
    waiting.append(link.absoluteString)
    send()
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    self.events = events
    send()
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    events = nil
    return nil
  }

  private func send() {
    guard let events else { return }
    while !waiting.isEmpty { events(waiting.removeFirst()) }
  }
}
