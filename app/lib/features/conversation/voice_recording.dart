// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../shell/system_services.dart';
import '../../shell/voice.dart';
import 'waveform.dart';

/// A voice message while the user makes it. It is in a file of the app's
/// cache until it is sent or thrown away.
class VoiceRecording extends ChangeNotifier {
  VoiceRecording(this._system);

  final SystemServices _system;

  /// The longest voice message.
  static const longest = Duration(seconds: 60);

  static const _tenth = Duration(milliseconds: 100);

  String? _path;
  VoiceRecorder? _recorder;
  StreamSubscription<int>? _listening;
  Future<Duration>? _ended;
  bool _ending = false;
  bool _over = false;
  bool _disposed = false;

  /// How loud it was in every tenth of a second so far.
  List<int> get loudness => _loudness;
  final _loudness = <int>[];

  /// Whether it has started. It may have ended since.
  bool get listening => _listening != null;

  /// How long it is so far.
  Duration get length => _tenth * _loudness.length;

  /// Whether it is as long as it can be.
  bool get full => length >= longest;

  /// Whether the phone has ended it before the user did.
  bool get brokenOff => _brokenOff;
  bool _brokenOff = false;

  /// Starts it. Fails as [SystemServices.recordVoice] does.
  Future<void> start() async {
    final path = await _system.newFile();
    if (_over) return;
    final recorder = await _system.recordVoice(to: path);
    _path = path;
    _recorder = recorder;
    // The user did not wait for it.
    if (_over) return _throwAway();
    _listening = recorder.loudness.listen(_hear, onDone: _onDone);
  }

  void _hear(int loudness) {
    if (full) return;
    _loudness.add(loudness);
    // What the file says about its length counts when it is sent.
    if (full) _end().ignore();
    _notify();
  }

  void _onDone() {
    if (!_ending) _brokenOff = true;
    _notify();
  }

  Future<Duration> _end() {
    _ending = true;
    return _ended ??= _recorder!.stop();
  }

  /// Ends it and gives it to [send]. Its file belongs to the core library
  /// once that has worked.
  Future<void> send(Future<void> Function(NewContent content) send) async {
    final length = await _end();
    await send(
      NewContent.voice(
        path: _path!,
        durationMs: length.inMilliseconds,
        waveform: Waveform.of(_loudness),
      ),
    );
    _path = null;
  }

  /// Ends it, and leaves nothing of it.
  Future<void> discard() async {
    if (_over) return;
    _over = true;
    // While it starts, that is done as soon as it has started.
    if (_recorder != null) await _throwAway();
  }

  Future<void> _throwAway() async {
    try {
      await _end();
    } on UsirError {
      // Then the file is of no use, which is all the same now.
    }
    if (_path case final path?) await _system.deleteFile(path);
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _listening?.cancel();
    super.dispose();
  }
}
