// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core_api/generated/api/error.dart';
import '../shell/system_services.dart';
import '../shell/voice.dart';

/// The microphone and the loudspeaker for voice messages. The native halves
/// are VoiceChannel.kt and VoiceChannel.swift. There is one of these.
class PhoneVoice {
  PhoneVoice() {
    _events.receiveBroadcastStream().listen(_onEvent);
    AppLifecycleListener(onHide: _onHide);
  }

  static const _system = MethodChannel('org.usir.app/voice');
  static const _events = EventChannel('org.usir.app/voice/events');

  /// What records and what plays, under the number that the native side knows
  /// it by.
  final _voices = <int, _Voice>{};
  int _last = 0;

  /// See [SystemServices.askForMicrophone].
  Future<MicrophoneAccess> askForMicrophone() async => MicrophoneAccess.values
      .byName((await _system.invokeMethod<String>('askForMicrophone'))!);

  /// See [SystemServices.recordVoice].
  Future<VoiceRecorder> record({required String to}) async {
    final recorder = _Recorder(++_last, _voices.remove);
    // What it hears can come before the answer does.
    _voices[recorder.id] = recorder;
    try {
      await _ask<void>('record', {'id': recorder.id, 'to': to});
    } on UsirError {
      _voices.remove(recorder.id);
      rethrow;
    }
    return recorder;
  }

  /// See [SystemServices.openVoice].
  VoicePlayer open(Uint8List sound) {
    final player = _Player(++_last, _voices.remove);
    _voices[player.id] = player;
    _system.invokeMethod<void>('open', {
      'id': player.id,
      'sound': sound,
      // It may have come only after the user had left.
      'plays': !_isHidden,
    });
    return player;
  }

  static bool get _isHidden => switch (WidgetsBinding.instance.lifecycleState) {
    AppLifecycleState.hidden || AppLifecycleState.paused => true,
    _ => false,
  };

  void _onHide() {
    for (final voice in _voices.values.toList()) {
      voice._onHide();
    }
  }

  void _onEvent(Object? event) {
    final what = event! as Map<Object?, Object?>;
    // One that is closed may still have said something.
    _voices[what['id']]?._onEvent(what);
  }

  static Future<T?> _ask<T>(String method, Object? arguments) async {
    try {
      return await _system.invokeMethod<T>(method, arguments);
    } on PlatformException catch (e) {
      throw UsirError(
        kind: switch (e.code) {
          SystemErrorCodes.microphoneBusy => ErrorKind.unavailable,
          // As the core library has it for its own files.
          'USIR_ARCHIVE_STORAGE_FULL' => ErrorKind.conflict,
          _ => ErrorKind.internal,
        },
        code: e.code,
        message: e.message ?? '',
      );
    }
  }
}

/// A voice message that is recorded or played.
abstract class _Voice {
  _Voice(this.id, this._forget);

  final int id;

  /// Once nothing more is to come.
  final ValueSetter<int> _forget;

  /// The user leaves the app.
  void _onHide();

  void _onEvent(Map<Object?, Object?> event);
}

class _Recorder extends _Voice implements VoiceRecorder {
  _Recorder(super.id, super._forget);

  final _loudness = StreamController<int>();

  @override
  Stream<int> get loudness => _loudness.stream;

  // The native side knows it until then, whoever ends it.
  @override
  Future<Duration> stop() => _stopped;

  late final _stopped = PhoneVoice._ask<int>(
    'stop',
    id,
  ).then((ms) => Duration(milliseconds: ms!));

  @override
  void _onHide() => _stopped.ignore();

  @override
  void _onEvent(Map<Object?, Object?> event) {
    if (event case {'loudness': final int loudness}) {
      _loudness.add(loudness);
    } else {
      _forget(id);
      _loudness.close();
    }
  }
}

class _Player extends _Voice implements VoicePlayer {
  _Player(super.id, super._forget);

  @override
  final ValueNotifier<VoicePlayerState> state = ValueNotifier(
    VoicePlayerState.preparing,
  );

  @override
  final ValueNotifier<Duration> position = ValueNotifier(Duration.zero);

  @override
  Duration? length;

  @override
  void play() => PhoneVoice._system.invokeMethod<void>('play', id);

  @override
  void pause() => PhoneVoice._system.invokeMethod<void>('pause', id);

  @override
  void close() {
    _forget(id);
    PhoneVoice._system.invokeMethod<void>('close', id);
    state.dispose();
    position.dispose();
  }

  @override
  void _onHide() => pause();

  @override
  void _onEvent(Map<Object?, Object?> event) {
    if (event['length'] case final int ms) length = Duration(milliseconds: ms);
    position.value = Duration(milliseconds: event['position']! as int);
    state.value = VoicePlayerState.values.byName(event['state']! as String);
  }
}
