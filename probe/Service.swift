import Foundation
import UserNotifications

func footprint(_ mark: String) {
  var info = task_vm_info_data_t()
  var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
  let status = withUnsafeMutablePointer(to: &info) {
    $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
      task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
    }
  }
  NSLog(
    "PROBE extension, %@: footprint %llu KB, peak %lld KB, available %ld KB, status %d", mark,
    info.phys_footprint / 1024, info.ledger_phys_footprint_peak / 1024, os_proc_available_memory() / 1024, status)
}

class NotificationService: UNNotificationServiceExtension {
  override init() {
    super.init()
    footprint("made")
  }

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    footprint("asked about \(request.content.userInfo.keys.map { "\($0)" }.sorted())")
    let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.org.usir.probe")
    NSLog("PROBE extension container: %@", container == nil ? "none" : "there")
    let content = request.content.mutableCopy() as! UNMutableNotificationContent
    content.title = "changed by the extension"
    contentHandler(content)
  }
}
