// SPDX-License-Identifier: AGPL-3.0-only

import Flutter
import ImageIO
import Photos

/// Adds pictures to the user's photos. The app sees none of them.
enum PhotoLibrary {
  /// Answers with false when the user does not let the app. The system asks
  /// them the first time.
  static func add(_ picture: URL, name: String, result: @escaping FlutterResult) {
    let answer = { (what: Any) in DispatchQueue.main.async { result(what) } }
    // The name of the file does not say what it is, and Photos takes no file
    // without an extension, whatever the options say. So it gets the bytes.
    guard let data = try? Data(contentsOf: picture, options: .mappedIfSafe),
      let source = CGImageSourceCreateWithData(data as CFData, nil), let kind = CGImageSourceGetType(source)
    else { return answer(FlutterError(code: "USIR_APP_FILE_UNREADABLE", message: nil, details: nil)) }
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { access in
      guard access == .authorized else { return answer(false) }
      PHPhotoLibrary.shared().performChanges {
        let options = PHAssetResourceCreationOptions()
        options.originalFilename = name
        options.uniformTypeIdentifier = kind as String
        PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: options)
      } completionHandler: { isAdded, error in
        answer(isAdded ? true : failure(error))
      }
    }
  }

  /// For Dart (`SystemErrorCodes`).
  private static func failure(_ error: Error?) -> FlutterError {
    let isFull = (error as? PHPhotosError)?.code == .notEnoughSpace
    let error = error as NSError?
    return FlutterError(
      code: isFull ? "USIR_ARCHIVE_STORAGE_FULL" : "USIR_APP_FILE_NOT_WRITTEN",
      message: "\(error?.domain ?? "") \(error?.code ?? 0)", details: nil)
  }
}
