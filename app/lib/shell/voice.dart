// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';

/// Whether the app may use the microphone
/// (`SystemServices.askForMicrophone`).
enum MicrophoneAccess {
  /// It may.
  allowed,

  /// The user does not let it, and the system does not ask them again: they
  /// change that in the settings of the phone.
  notAllowed,

  /// This phone has none.
  missing,
}

/// The microphone while it records a voice message
/// (`SystemServices.recordVoice`).
///
/// What it hears goes into the file and nowhere else. Other apps are silent
/// meanwhile, and go on afterwards.
abstract interface class VoiceRecorder {
  /// How loud it was in every tenth of a second, as soon as that is
  /// recorded: from 0, at −50 dBFS or below, to 100, at 0 dBFS, in even steps
  /// of decibels. So the number of them says how long the recording is.
  ///
  /// It ends when the recording does: after [stop], or because the phone has
  /// ended it. The phone does that when a call comes in, when the app goes to
  /// the background, and when there is no room left. What it has recorded by
  /// then stays.
  Stream<int> get loudness;

  /// Ends the recording, if the phone has not done that yet, and closes the
  /// file. Gives how long it is. Fails with a [UsirError] when the file is of
  /// no use.
  Future<Duration> stop();
}

/// The loudspeaker while it plays a voice message
/// (`SystemServices.openVoice`), or whatever the user has connected to the
/// phone to listen with.
///
/// It plays from the memory: what it plays is in no file. Other apps are
/// silent meanwhile, and go on afterwards.
abstract interface class VoicePlayer {
  /// What it is doing.
  ///
  /// The phone pauses it when a call comes in, when the app goes to the
  /// background, and when the user unplugs their headphones. It never goes on
  /// by itself then.
  ValueListenable<VoicePlayerState> get state;

  /// How far it is, about ten times a second while it plays.
  ValueListenable<Duration> get position;

  /// How long the voice message really is, whatever the sender said; null
  /// while it is not known.
  Duration? get length;

  /// Goes on after a pause.
  void play();

  /// Stops for now.
  void pause();

  /// Stops, at once. Nothing else is called after it.
  void close();
}

/// What a [VoicePlayer] is doing.
enum VoicePlayerState {
  /// It is about to play.
  preparing,

  /// It plays.
  playing,

  /// It has stopped for now.
  paused,

  /// It has played all of it.
  ended,

  /// This phone cannot play it.
  failed,
}

/// The player of a phone that cannot play anything.
class NoVoicePlayer implements VoicePlayer {
  const NoVoicePlayer();

  @override
  ValueListenable<VoicePlayerState> get state =>
      const _Constant(VoicePlayerState.failed);

  @override
  ValueListenable<Duration> get position => const _Constant(Duration.zero);

  @override
  Duration? get length => null;

  @override
  void play() {}

  @override
  void pause() {}

  @override
  void close() {}
}

/// A value that never changes.
class _Constant<T> implements ValueListenable<T> {
  const _Constant(this.value);

  @override
  final T value;

  @override
  void addListener(VoidCallback listener) {}

  @override
  void removeListener(VoidCallback listener) {}
}
