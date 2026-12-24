// SPDX-License-Identifier: AGPL-3.0-only

import QuickLook
import UIKit

/// Shows a file over the app, and from there the user can hand it to another
/// app.
@MainActor
final class FilePreview: NSObject, QLPreviewControllerDataSource, QLPreviewControllerDelegate {
  static let shared = FilePreview()

  /// The one that is open.
  private var file = URL(fileURLWithPath: "/")

  /// What the system does not know how to show, the user can hand on right
  /// away. The file has a directory of its own, which goes once the user has
  /// closed it.
  func open(_ file: URL) {
    guard QLPreviewController.canPreview(file as NSURL), let page = UIApplication.shared.topPage else {
      return PhoneChannel.share(file) { Self.delete(file) }
    }
    self.file = file
    let preview = QLPreviewController()
    preview.dataSource = self
    preview.delegate = self
    page.present(preview, animated: true)
  }

  private static func delete(_ file: URL) {
    try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
  }

  func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }

  func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> QLPreviewItem {
    file as NSURL
  }

  func previewControllerDidDismiss(_ controller: QLPreviewController) { Self.delete(file) }
}
