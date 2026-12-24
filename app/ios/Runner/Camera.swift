// SPDX-License-Identifier: AGPL-3.0-only

import AVFoundation
import Flutter
import UIKit

/// The camera on the back of the phone, from `start` until `stop`: the page
/// shows what it sees, and `tell` gets the codes in there. Used on the main
/// thread, where `tell` is called as well.
final class Camera: NSObject, FlutterTexture, AVCaptureVideoDataOutputSampleBufferDelegate,
  AVCaptureMetadataOutputObjectsDelegate
{
  private let textures: FlutterTextureRegistry
  private let tell: ([String: Any]) -> Void
  private var texture: Int64?

  /// What Dart knows about the picture.
  private var shown: [String: Int]?

  /// Turning it on takes a while. What follows is only for this queue.
  private let queue = DispatchQueue(label: "org.usir.app.camera")
  private let session = AVCaptureSession()
  private let pictures = AVCaptureVideoDataOutput()
  private let codes = AVCaptureMetadataOutput()

  /// Whether somebody wants the codes.
  private var isLooking = true

  /// The newest picture, which Flutter takes on a thread of its own.
  private let lock = NSLock()
  private var newest: CVPixelBuffer?

  init(_ textures: FlutterTextureRegistry, tell: @escaping ([String: Any]) -> Void) {
    self.textures = textures
    self.tell = tell
  }

  func start(_ device: AVCaptureDevice) {
    texture = textures.register(self)
    for name in [AVCaptureSession.wasInterruptedNotification, AVCaptureSession.runtimeErrorNotification] {
      NotificationCenter.default.addObserver(self, selector: #selector(hasStopped), name: name, object: session)
    }
    queue.async { [self] in
      if setUp(device) { session.startRunning() } else { hasStopped() }
    }
  }

  /// Turns it off. Nothing is told after this.
  func stop() {
    NotificationCenter.default.removeObserver(self)
    if let texture { textures.unregisterTexture(texture) }
    texture = nil
    queue.async { [self] in
      session.stopRunning()
      pictures.setSampleBufferDelegate(nil, queue: nil)
      codes.setMetadataObjectsDelegate(nil, queue: nil)
    }
  }

  /// Whether somebody wants the codes.
  func look(_ wanted: Bool) {
    queue.async { [self] in
      isLooking = wanted
      if codes.availableMetadataObjectTypes.contains(.qr) { codes.metadataObjectTypes = wanted ? [.qr] : [] }
    }
  }

  private func setUp(_ device: AVCaptureDevice) -> Bool {
    guard let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return false }
    session.beginConfiguration()
    defer { session.commitConfiguration() }
    session.addInput(input)
    if session.canSetSessionPreset(.hd1920x1080) { session.sessionPreset = .hd1920x1080 }
    guard session.canAddOutput(pictures) else { return false }
    session.addOutput(pictures)
    // The kind that Flutter draws.
    pictures.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
    pictures.setSampleBufferDelegate(self, queue: queue)
    guard session.canAddOutput(codes) else { return false }
    session.addOutput(codes)
    guard codes.availableMetadataObjectTypes.contains(.qr) else { return false }
    codes.metadataObjectTypes = isLooking ? [.qr] : []
    codes.setMetadataObjectsDelegate(self, queue: queue)
    // The code is on the screen of another phone.
    if device.isAutoFocusRangeRestrictionSupported, (try? device.lockForConfiguration()) != nil {
      device.autoFocusRangeRestriction = .near
      device.unlockForConfiguration()
    }
    return true
  }

  /// Another app has taken it, such as for a call, or it does not work. It
  /// stays off until the user asks for it. When the app goes to the
  /// background, Dart has turned it off or does so now.
  @objc private func hasStopped() {
    DispatchQueue.main.async { [self] in
      guard texture != nil else { return }
      tell(["what": "busy"])
      stop()
    }
  }

  func captureOutput(
    _ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection
  ) {
    guard let picture = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
    lock.lock()
    newest = picture
    lock.unlock()
    let (width, height) = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
    DispatchQueue.main.async { [self] in
      guard let texture else { return }
      show(["texture": Int(texture), "width": width, "height": height])
      textures.textureFrameAvailable(texture)
    }
  }

  /// Tells Dart how to show the picture: once it is there, and again when the
  /// phone is turned.
  @MainActor
  private func show(_ picture: [String: Int]) {
    let scene = UIApplication.shared.connectedScenes.first { $0 is UIWindowScene } as? UIWindowScene
    // As it comes it is upright when the lower end of the phone is on the right.
    let turns =
      switch scene?.interfaceOrientation {
      case .landscapeRight: 0
      case .landscapeLeft: 2
      case .portraitUpsideDown: 3
      default: 1
      }
    let now = picture.merging(["turns": turns, "drawnTurns": turns]) { $1 }
    if now == shown { return }
    shown = now
    tell(["what": "picture"].merging(now as [String: Any]) { $1 })
  }

  func metadataOutput(
    _ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection
  ) {
    for case let code as AVMetadataMachineReadableCodeObject in objects {
      guard let text = code.stringValue, !text.isEmpty else { continue }
      let event: [String: Any] = [
        "what": "code", "text": text, "x": Double(code.bounds.midX), "y": Double(code.bounds.midY),
      ]
      DispatchQueue.main.async { [self] in
        if texture != nil { tell(event) }
      }
    }
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    return newest.map(Unmanaged.passRetained)
  }
}
