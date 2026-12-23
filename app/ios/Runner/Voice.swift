// SPDX-License-Identifier: AGPL-3.0-only

import AVFoundation
import AudioToolbox

/// What records or plays a voice message. All of it happens on `voiceQueue`.
protocol Voice: AnyObject {
  /// Another one begins, or something more important than this app wants to be
  /// heard.
  func interrupt()

  /// Ends it for good.
  func close()
}

/// The microphone and the loudspeaker take up to a few tenths of a second to
/// turn on and off.
let voiceQueue = DispatchQueue(label: "org.usir.app.voice")

/// Why something does not work, with the code for Dart.
struct VoiceFailure: Error {
  let code: String
  var cause: NSError?
}

/// Does `work` ten times a second, until it is cancelled.
private func everyTenth(_ work: @escaping () -> Void) -> DispatchSourceTimer {
  let timer = DispatchSource.makeTimerSource(queue: voiceQueue)
  timer.schedule(deadline: .now() + .milliseconds(100), repeating: .milliseconds(100))
  timer.setEventHandler(handler: work)
  timer.resume()
  return timer
}

/// While a `Voice` records or plays, no other one does, and other apps are
/// quiet.
final class Quiet: NSObject {
  private let session = AVAudioSession.sharedInstance()
  private var voice: Voice?
  private var end: DispatchWorkItem?

  override init() {
    super.init()
    // After the second one, whatever the app had of it no longer works.
    for name in [AVAudioSession.interruptionNotification, AVAudioSession.mediaServicesWereResetNotification] {
      NotificationCenter.default.addObserver(self, selector: #selector(wasInterrupted), name: name, object: nil)
    }
  }

  /// False during a phone call.
  func take(for next: Voice, _ category: AVAudioSession.Category) -> Bool {
    if voice !== next { voice?.interrupt() }
    end?.cancel()
    do {
      try session.setCategory(category, mode: .default)
      try session.setActive(true)
    } catch {
      give()
      return false
    }
    voice = next
    return true
  }

  /// The next one may follow at once: then the music does not come back in
  /// between.
  func giveBack(from: Voice) {
    guard voice === from else { return }
    voice = nil
    let end = DispatchWorkItem { [weak self] in self?.give() }
    self.end = end
    voiceQueue.asyncAfter(deadline: .now() + .milliseconds(500), execute: end)
  }

  private func give() {
    try? session.setActive(false, options: .notifyOthersOnDeactivation)
  }

  @objc private func wasInterrupted(_ notification: Notification) {
    let kind = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
    if kind == AVAudioSession.InterruptionType.ended.rawValue { return }
    voiceQueue.async { [self] in voice?.interrupt() }
  }
}

/// Records what the microphone hears to a file: AAC in an MP4 file, one
/// channel, about 240 KB a minute. It goes on until `stop`, or until something
/// else needs the microphone or the phone is full; what is there by then
/// stays. The user has let the app use the microphone.
final class VoiceRecorder: NSObject, Voice, AVAudioRecorderDelegate {
  private static let busy = "USIR_APP_MICROPHONE_BUSY"

  private let quiet: Quiet
  private let file: URL
  private let tell: ([String: Any]) -> Void
  private let recorder: AVAudioRecorder
  private var ticks: DispatchSourceTimer?

  /// The tenths of a second that Dart has heard of.
  private var told = 0
  private var hasEnded = false

  /// In milliseconds, once it has ended; nil when the file is of no use.
  private var length: Int?

  init(_ quiet: Quiet, to file: URL, tell: @escaping ([String: Any]) -> Void) throws {
    self.quiet = quiet
    self.file = file
    self.tell = tell
    if Self.isFull(file) { throw VoiceFailure(code: "USIR_ARCHIVE_STORAGE_FULL") }
    do {
      recorder = try AVAudioRecorder(
        url: file,
        settings: [
          // The name of the file does not say it.
          AVAudioFileTypeKey: kAudioFileM4AType,
          AVFormatIDKey: kAudioFormatMPEG4AAC,
          AVNumberOfChannelsKey: 1,
          // There is little in a voice above half of this.
          AVSampleRateKey: 24_000,
          AVEncoderBitRateKey: 32_000,
        ])
    } catch {
      throw VoiceFailure(code: "USIR_APP_FILE_NOT_WRITTEN", cause: error as NSError)
    }
    super.init()
    recorder.delegate = self
    recorder.isMeteringEnabled = true
    // Without the user's permission it would record silence.
    let isAllowed = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
    guard isAllowed, quiet.take(for: self, .record), recorder.record() else {
      quiet.giveBack(from: self)
      try? FileManager.default.removeItem(at: file)
      throw VoiceFailure(code: Self.busy)
    }
    ticks = everyTenth { [weak self] in self?.tick() }
  }

  private func tick() {
    guard recorder.isRecording, !Self.isFull(file) else { return interrupt() }
    recorder.updateMeters()
    let loudness = Self.loudness(recorder.peakPower(forChannel: 0))
    // As many of them as there are tenths of a second, also when one was late.
    while told < Int(recorder.currentTime * 10) {
      tell(["loudness": loudness])
      told += 1
    }
  }

  /// Ends it, if nothing else has. Answers how long it is, if it is of any use.
  func stop() -> Int? {
    if hasEnded { return length }
    hasEnded = true
    ticks?.cancel()
    recorder.stop()
    quiet.giveBack(from: self)
    if let sound = try? AVAudioFile(forReading: file) {
      length = Int(Double(sound.length) / sound.fileFormat.sampleRate * 1000)
    }
    tell(["ended": true])
    return length
  }

  func interrupt() {
    _ = stop()
  }

  func close() {
    _ = stop()
  }

  func audioRecorderEncodeErrorDidOccur(_ recorder: AVAudioRecorder, error: Error?) {
    voiceQueue.async { [self] in interrupt() }
  }

  /// Whether there is room for less than four minutes. With no room at all,
  /// the file could not be ended properly.
  private static func isFull(_ file: URL) -> Bool {
    let directory = file.deletingLastPathComponent()
    let room = try? directory.resourceValues(forKeys: [.volumeAvailableCapacityKey]).volumeAvailableCapacity
    return room ?? 0 < 1 << 20
  }

  /// From 0 to 100, even in decibels: 0 for 50 below the loudest there is, and
  /// less.
  private static func loudness(_ decibels: Float) -> Int {
    Int(min(max(2 * (decibels + 50), 0), 100).rounded())
  }
}

/// Plays a voice message that is only in memory. It stops for a phone call, and
/// when the user pulls out the headphones: from then on others would hear it.
final class VoicePlayer: NSObject, Voice, AVAudioPlayerDelegate {
  private let quiet: Quiet
  private let tell: ([String: Any]) -> Void

  /// Nil when the phone cannot play it.
  private let player: AVAudioPlayer?

  /// While it plays.
  private var ticks: DispatchSourceTimer?

  init(_ quiet: Quiet, _ sound: Data, plays: Bool, tell: @escaping ([String: Any]) -> Void) {
    self.quiet = quiet
    self.tell = tell
    player = try? AVAudioPlayer(data: sound)
    super.init()
    player?.delegate = self
    NotificationCenter.default.addObserver(
      self, selector: #selector(routeHasChanged), name: AVAudioSession.routeChangeNotification, object: nil)
    if plays || player == nil { play() } else { say("paused") }
  }

  /// From the start again when it has ended.
  func play() {
    guard let player else { return say("failed") }
    if ticks != nil { return }
    guard quiet.take(for: self, .playback) else { return say("paused") }
    guard player.play() else { return end("failed") }
    say("playing")
    ticks = everyTenth { [weak self] in self?.say("playing") }
  }

  func pause() {
    if ticks == nil { return }
    player?.pause()
    end("paused")
  }

  func interrupt() {
    pause()
  }

  func close() {
    pause()
  }

  private func end(_ state: String) {
    ticks?.cancel()
    ticks = nil
    quiet.giveBack(from: self)
    say(state)
  }

  /// `state` is its name in Dart, app/lib/shell/voice.dart.
  private func say(_ state: String) {
    var event: [String: Any] = ["state": state, "position": 0]
    if let player, state != "failed" {
      let length = Int(player.duration * 1000)
      event["length"] = length
      // At the end it is back at the start already.
      event["position"] = state == "ended" ? length : Int(player.currentTime * 1000)
    }
    tell(event)
  }

  func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully isWhole: Bool) {
    voiceQueue.async { [self] in
      // It may have been paused since, or started again.
      if ticks != nil, !player.isPlaying { end(isWhole ? "ended" : "failed") }
    }
  }

  @objc private func routeHasChanged(_ notification: Notification) {
    let reason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
    guard reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
    voiceQueue.async { [self] in pause() }
  }
}
