// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import ImageIO
import PhotosUI
import UIKit
import UniformTypeIdentifiers

/// The system's dialogs in which the user chooses a file or pictures and says
/// where to keep a file. The files can have many gigabytes: the system copies
/// them, in a thread of their own, and on the phone's own storage a copy takes
/// no room.
@MainActor
final class FileDialogs: NSObject, UIDocumentPickerDelegate, PHPickerViewControllerDelegate,
  UIAdaptivePresentationControllerDelegate
{
  static let shared = FileDialogs()

  /// What is to happen with what the user has chosen, or with nil once they
  /// have closed the dialog; there while one is open.
  private var next: ((Any?) -> Void)?

  /// Copies a file of the user's to `copy` and answers with its name, or with
  /// nil.
  func pick(to copy: URL, limit: Int?, result: @escaping FlutterResult) {
    let dialog = UIDocumentPickerViewController(forOpeningContentTypes: [.data])
    showFiles(dialog, closed: nil, result) { file in
      DispatchQueue.global(qos: .userInitiated).async {
        let answer = Self.bring(file, to: copy, limit: limit)
        DispatchQueue.main.async { result(answer) }
      }
    }
  }

  /// Answers with the bytes of one of the user's pictures, or with nil. The
  /// dialog is no part of the app, which sees only what they choose.
  func pickPicture(limit: Int, result: @escaping FlutterResult) {
    var pictures = PHPickerConfiguration()
    pictures.filter = .images
    // As they are: otherwise the system turns some into another format first.
    pictures.preferredAssetRepresentationMode = .current
    showPictures(pictures, result) { chosen in
      // It may have to come from the user's cloud.
      chosen[0].loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { file, error in
        // The file is gone once this is over.
        let answer = Self.bytes(of: file, error, limit: limit)
        DispatchQueue.main.async { result(answer) }
      }
    }
  }

  /// Copies the pictures that the user chooses to `copies`, where there is a
  /// place for as many as the user may choose. Answers with what has become of
  /// them, or with nil.
  func pickPictures(to copies: [URL], result: @escaping FlutterResult) {
    var pictures = PHPickerConfiguration()
    pictures.filter = .images
    pictures.selectionLimit = copies.count
    // They get numbers.
    pictures.selection = .ordered
    // The system makes JPEG files of what other phones cannot read.
    pictures.preferredAssetRepresentationMode = .compatible
    showPictures(pictures, result) { chosen in
      Task { result(await Self.bring(chosen, to: copies)) }
    }
  }

  private func showPictures(
    _ pictures: PHPickerConfiguration, _ result: @escaping FlutterResult, next: @escaping ([NSItemProvider]) -> Void
  ) {
    let dialog = PHPickerViewController(configuration: pictures)
    dialog.delegate = self
    show(dialog, closed: nil, result, next: next)
  }

  /// Copies `file` to where the user wants it; false when that is nowhere.
  func keep(_ file: URL, name: String, result: @escaping FlutterResult) {
    let files = FileManager.default
    // The dialog takes the name from the file.
    let directory = file.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
    let named = directory.appendingPathComponent(name)
    do {
      try files.createDirectory(at: directory, withIntermediateDirectories: true)
      try files.copyItem(at: file, to: named)
    } catch {
      try? files.removeItem(at: directory)
      return result(Self.failure(error, otherwise: "USIR_APP_FILE_NOT_WRITTEN"))
    }
    let done: FlutterResult = {
      try? files.removeItem(at: directory)
      result($0)
    }
    showFiles(UIDocumentPickerViewController(forExporting: [named], asCopy: true), closed: false, done) { _ in
      // The dialog has copied it, and tells the place only as a sign of that.
      done(true)
    }
  }

  private func showFiles(
    _ dialog: UIDocumentPickerViewController, closed: Bool?, _ result: @escaping FlutterResult,
    next: @escaping (URL) -> Void
  ) {
    dialog.shouldShowFileExtensions = true
    dialog.delegate = self
    show(dialog, closed: closed, result, next: next)
  }

  private func show<Choice>(
    _ dialog: UIViewController, closed: Bool?, _ result: @escaping FlutterResult, next: @escaping (Choice) -> Void
  ) {
    guard self.next == nil, let page = UIApplication.shared.topPage else { return result(closed) }
    self.next = { choice in
      if let choice = choice as? Choice { next(choice) } else { result(closed) }
    }
    dialog.presentationController?.delegate = self
    page.present(dialog, animated: true)
  }

  private func close(with choice: Any?) {
    let next = next
    self.next = nil
    next?(choice)
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    close(with: urls.first)
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    close(with: nil)
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    close(with: results.isEmpty ? nil : results.map(\.itemProvider))
  }

  /// The user pulled it down.
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    close(with: nil)
  }

  /// Copies `file`, which may be in a cloud, and then this waits for it. Gives
  /// its name or what went wrong.
  private nonisolated static func bring(_ file: URL, to copy: URL, limit: Int?) -> Any {
    let isOpen = file.startAccessingSecurityScopedResource()
    defer { if isOpen { file.stopAccessingSecurityScopedResource() } }
    if isLarger(file, than: limit) { return tooLarge }
    var failed: Error?
    var unreachable: NSError?
    NSFileCoordinator().coordinate(readingItemAt: file, error: &unreachable) { file in
      do { try FileManager.default.copyItem(at: file, to: copy) } catch { failed = error }
    }
    if let error = failed ?? unreachable {
      try? FileManager.default.removeItem(at: copy)
      return failure(error, otherwise: "USIR_APP_FILE_UNREADABLE")
    }
    if isLarger(copy, than: limit) {
      try? FileManager.default.removeItem(at: copy)
      return tooLarge
    }
    return file.lastPathComponent
  }

  /// What is in `file`, or what went wrong.
  private nonisolated static func bytes(of file: URL?, _ error: Error?, limit: Int) -> Any {
    do {
      guard let file else { throw error ?? CocoaError(.fileReadUnknown) }
      return isLarger(file, than: limit) ? tooLarge : FlutterStandardTypedData(bytes: try Data(contentsOf: file))
    } catch {
      return failure(error, otherwise: "USIR_APP_FILE_UNREADABLE")
    }
  }

  /// Copies the pictures, one after the other, and gives what has become of
  /// them. What cannot be read is only counted.
  private nonisolated static func bring(_ pictures: [NSItemProvider], to copies: [URL]) async -> Any {
    var brought: [[String: Any]] = []
    for picture in pictures.prefix(copies.count) {
      let copy = copies[brought.count]
      do {
        try await bring(picture, to: copy)
        let size = try copy.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        brought.append(["path": copy.path, "bytes": size])
      } catch {
        try? FileManager.default.removeItem(at: copy)
        if isFull(error) {
          for copy in copies { try? FileManager.default.removeItem(at: copy) }
          return failure(error, otherwise: "")
        }
      }
    }
    return ["pictures": brought, "unreadable": pictures.count - brought.count, "tooMany": 0]
  }

  /// In a format that the core library knows.
  private nonisolated static func bring(_ picture: NSItemProvider, to copy: URL) async throws {
    let known = [UTType.jpeg, .png, .webP, .gif].map(\.identifier)
    // The best comes first.
    let format = picture.registeredTypeIdentifiers.first(where: known.contains)
    try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
      picture.loadFileRepresentation(forTypeIdentifier: format ?? UTType.image.identifier) { file, error in
        // The file is gone once this is over.
        done.resume(
          with: Result {
            guard let file else { throw error ?? CocoaError(.fileReadUnknown) }
            if format == nil { return try makeJPEG(of: file, at: copy) }
            try FileManager.default.copyItem(at: file, to: copy)
          })
      }
    }
  }

  private nonisolated static func makeJPEG(of picture: URL, at copy: URL) throws {
    let upright: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
      // Each point takes four bytes of memory meanwhile.
      kCGImageSourceThumbnailMaxPixelSize: 8192,
    ]
    guard let source = CGImageSourceCreateWithURL(picture as CFURL, nil),
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, upright as CFDictionary)
    else { throw CocoaError(.fileReadCorruptFile) }
    let jpeg = NSMutableData()
    guard let target = CGImageDestinationCreateWithData(jpeg, UTType.jpeg.identifier as CFString, 1, nil)
    else { throw CocoaError(.fileReadUnknown) }
    CGImageDestinationAddImage(target, image, [kCGImageDestinationLossyCompressionQuality: 0.9] as CFDictionary)
    guard CGImageDestinationFinalize(target) else { throw CocoaError(.fileReadUnknown) }
    try jpeg.write(to: copy)
  }

  private nonisolated static var tooLarge: FlutterError {
    FlutterError(code: "USIR_APP_FILE_TOO_LARGE", message: nil, details: nil)
  }

  private nonisolated static func isLarger(_ file: URL, than limit: Int?) -> Bool {
    guard let limit, let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize else { return false }
    return size > limit
  }

  /// For Dart (`SystemErrorCodes`). What the system says about it can have the
  /// name of the file.
  private nonisolated static func failure(_ error: Error, otherwise code: String) -> FlutterError {
    let code = isFull(error) ? "USIR_ARCHIVE_STORAGE_FULL" : code
    let error = error as NSError
    return FlutterError(code: code, message: "\(error.domain) \(error.code)", details: nil)
  }

  /// Whether there is no room, which can be the reason for another error.
  private nonisolated static func isFull(_ error: Error) -> Bool {
    if (error as? CocoaError)?.code == .fileWriteOutOfSpace { return true }
    return ((error as NSError).userInfo[NSUnderlyingErrorKey] as? Error).map(isFull) ?? false
  }
}

extension UIApplication {
  /// The page or dialog of the app that is in front.
  var topPage: UIViewController? {
    let windows = connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    var page = windows.first(where: \.isKeyWindow)?.rootViewController
    while let above = page?.presentedViewController { page = above }
    return page
  }
}
