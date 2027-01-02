// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import Network

/// Which network the phone uses, now and whenever that changes; the Dart half
/// is app/lib/platform/network.dart, and the names are those of
/// `NetworkKind`.
final class NetworkChannel: NSObject, FlutterStreamHandler {
  private var monitor: NWPathMonitor?
  private var last: (kind: String, interface: String?)?

  static func register(with messenger: FlutterBinaryMessenger) {
    FlutterEventChannel(name: "org.usir.app/network", binaryMessenger: messenger).setStreamHandler(NetworkChannel())
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    _ = onCancel(withArguments: nil)
    // One that has been cancelled does not start again.
    let monitor = NWPathMonitor()
    // It keeps this, also when it is cancelled, so this must not keep it.
    monitor.pathUpdateHandler = { [weak self, weak monitor] path in
      guard let self, let monitor, self.monitor === monitor else { return }
      let now = (kind: Self.kind(of: path), interface: path.availableInterfaces.first?.name)
      if let last = self.last {
        if last == now { return }
        // A VPN is on or off: nothing is connected any more.
        if last.kind == now.kind { events("none") }
      }
      self.last = now
      events(now.kind)
    }
    self.monitor = monitor
    monitor.start(queue: .main)
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    monitor?.cancel()
    monitor = nil
    last = nil
    return nil
  }

  private static func kind(of path: NWPath) -> String {
    if path.status == .unsatisfied { return "none" }
    if path.usesInterfaceType(.wifi) || path.usesInterfaceType(.wiredEthernet) { return "wifi" }
    return path.usesInterfaceType(.cellular) ? "cellular" : "unknown"
  }
}
