// SPDX-License-Identifier: AGPL-3.0-only

import AVFoundation
import Flutter

/// The microphone and the loudspeaker for voice messages; the Dart half is
/// app/lib/platform/phone_voice.dart. It gives a number to each voice message
/// that it records or plays, and hears about it with that number. Flutter calls
/// it on the main thread.
final class VoiceChannel: NSObject, FlutterStreamHandler {
  private var events: FlutterEventSink?

  /// From here on only for `voiceQueue`.
  private lazy var quiet = Quiet()
  private var voices: [Int: Voice] = [:]

  static func register(with messenger: FlutterBinaryMessenger) {
    let channel = VoiceChannel()
    FlutterEventChannel(name: "org.usir.app/voice/events", binaryMessenger: messenger).setStreamHandler(channel)
    FlutterMethodChannel(name: "org.usir.app/voice", binaryMessenger: messenger)
      .setMethodCallHandler { call, result in channel.answer(call, result) }
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    self.events = events
    return nil
  }

  /// Dart is no longer there.
  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    events = nil
    voiceQueue.async { [self] in
      voices.values.forEach { $0.close() }
      voices = [:]
    }
    return nil
  }

  private func answer(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let values = call.arguments as? [String: Any] ?? [:]
    let id = call.arguments as? Int ?? values["id"] as? Int ?? 0
    switch call.method {
    case "askForMicrophone":
      // Answers at once when the user has decided before. Every iPhone has one.
      AVCaptureDevice.requestAccess(for: .audio) { isAllowed in
        DispatchQueue.main.async { result(isAllowed ? "allowed" : "notAllowed") }
      }
    case "record":
      let file = URL(fileURLWithPath: values["to"] as? String ?? "")
      work(result) { [self] in
        voices[id] = try VoiceRecorder(quiet, to: file) { [weak self] in self?.tell(id, $0) }
        return nil
      }
    case "stop":
      work(result) { [self] in
        let recorder = voices.removeValue(forKey: id) as? VoiceRecorder
        guard let length = recorder?.stop() else { throw VoiceFailure(code: "USIR_APP_FILE_NOT_WRITTEN") }
        return length
      }
    case "open":
      let sound = (values["sound"] as? FlutterStandardTypedData)?.data ?? Data()
      let plays = values["plays"] as? Bool ?? false
      work(result) { [self] in
        voices[id] = VoicePlayer(quiet, sound, plays: plays) { [weak self] in self?.tell(id, $0) }
        return nil
      }
    case "play":
      work(result) { [self] in
        (voices[id] as? VoicePlayer)?.play()
        return nil
      }
    case "pause":
      work(result) { [self] in
        (voices[id] as? VoicePlayer)?.pause()
        return nil
      }
    case "close":
      work(result) { [self] in
        voices.removeValue(forKey: id)?.close()
        return nil
      }
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func tell(_ id: Int, _ event: [String: Any]) {
    DispatchQueue.main.async { [self] in events?(event.merging(["id": id]) { $1 }) }
  }

  /// Does `work` on `voiceQueue` and gives Dart what it answers.
  private func work(_ result: @escaping FlutterResult, _ work: @escaping () throws -> Int?) {
    voiceQueue.async {
      let answer: Any?
      do {
        answer = try work()
      } catch {
        // What the cause says can have the path of the file.
        let failure = error as? VoiceFailure
        let cause = failure?.cause.map { "\($0.domain) \($0.code)" }
        answer = FlutterError(code: failure?.code ?? "internal", message: cause, details: nil)
      }
      DispatchQueue.main.async { result(answer) }
    }
  }
}
