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
      let isSame = self.last.map { $0 == now } ?? false
      // First, or what the core library asks next goes the old way.
      let wasCut = now.kind != "none" && Connections.end(besides: isSame ? nil : now.interface)
      if isSame && !wasCut { return }
      // A VPN is on or off, or this is another Wi-Fi: nothing is connected any more.
      if self.last?.kind == now.kind { events("none") }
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

/// The app's TCP connections. Each stays with the address of the phone that it
/// began with. iOS ends none when the phone loses this address, and says
/// nothing: whoever waits for an answer waits until the time for it is over.
/// Nor does it end any when there is Wi-Fi again: they go on over the mobile
/// network.
private enum Connections {
  /// Ends those that do not come from an address of `interface`, or of any one
  /// when that is nil, and says whether there were some. Whoever uses one sees
  /// it end. What goes to the app itself or to another phone in the same Wi-Fi
  /// stays, such as the move to a new phone: it does not matter to them what
  /// network the phone uses for the rest.
  static func end(besides interface: String?) -> Bool {
    guard let phone = OwnAddress.all() else { return false }
    var found = false
    for socket in 0..<getdtablesize() {
      var type: Int32 = 0
      var size = socklen_t(MemoryLayout.size(ofValue: type))
      // The direct channels of private chats are UDP, and find another way themselves.
      guard getsockopt(socket, SOL_SOCKET, SO_TYPE, &type, &size) == 0, type == SOCK_STREAM,
        let from = address(of: socket, getsockname)
      else { continue }
      let to = address(of: socket, getpeername)
      let stays = phone.contains {
        $0.bytes == from && (interface == nil || $0.interface == interface || $0.isNear(to))
      }
      // One that is connected to nothing says so and stays as it is. Another error is that of a
      // last word which has no way out any more.
      if !stays && (shutdown(socket, SHUT_RDWR) == 0 || errno != ENOTCONN) { found = true }
    }
    return found
  }

  private static func address(
    of socket: Int32, _ side: (Int32, UnsafeMutablePointer<sockaddr>?, UnsafeMutablePointer<socklen_t>?) -> Int32
  ) -> [UInt8]? {
    var address = sockaddr_storage()
    var size = socklen_t(MemoryLayout.size(ofValue: address))
    return withUnsafeMutablePointer(to: &address) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        side(socket, $0, &size) == 0 ? OwnAddress.bytes(of: $0, as: $0) : nil
      }
    }
  }
}

/// One of the addresses that the phone has now.
private struct OwnAddress {
  let interface: String
  let bytes: [UInt8]
  /// Which bits are the same in its whole local network.
  let mask: [UInt8]

  /// Nil if the system does not tell.
  static func all() -> [OwnAddress]? {
    var list: UnsafeMutablePointer<ifaddrs>?
    guard getifaddrs(&list) == 0, let first = list else { return nil }
    defer { freeifaddrs(first) }
    return sequence(first: first) { $0.pointee.ifa_next }.compactMap {
      guard let address = $0.pointee.ifa_addr, let bytes = bytes(of: address, as: address) else { return nil }
      let mask = $0.pointee.ifa_netmask.flatMap { self.bytes(of: $0, as: address) }
      return OwnAddress(
        interface: String(cString: $0.pointee.ifa_name), bytes: bytes,
        mask: mask ?? bytes.map { _ in 255 })
    }
  }

  /// Whether the other one is in the same local network.
  func isNear(_ other: [UInt8]?) -> Bool {
    guard let other, other.count == bytes.count else { return false }
    return mask.indices.allSatisfy { (bytes[$0] ^ other[$0]) & mask[$0] == 0 }
  }

  /// Without the port; nil for what is not of the internet. A mask does not
  /// say of what it is, and leaves out the zeros at its end.
  static func bytes(of address: UnsafePointer<sockaddr>, as known: UnsafePointer<sockaddr>) -> [UInt8]? {
    let place: Range<Int>
    switch Int32(known.pointee.sa_family) {
    case AF_INET: place = 4..<8
    case AF_INET6: place = 8..<24
    default: return nil
    }
    let size = Int(address.pointee.sa_len)
    return place.map { $0 < size ? UnsafeRawPointer(address).load(fromByteOffset: $0, as: UInt8.self) : 0 }
  }
}
