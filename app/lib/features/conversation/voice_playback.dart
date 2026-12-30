// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../shell/system_services.dart';
import '../../shell/voice.dart';
import 'attachments.dart';

/// The voice message that the user listens to in a conversation, one at a
/// time. One that is not on this phone yet comes first.
class VoicePlayback extends ChangeNotifier {
  VoicePlayback(
    this._conversation, {
    required this.source,
    required this.find,
    required this.after,
    required this.onError,
  });

  final Conversation _conversation;

  /// Where one comes from that is not on this phone yet.
  final ContentSource Function() source;

  /// Looks for a message among those that are loaded.
  final MessageView? Function(String messageId) find;

  /// The message after another one, if there is one and both are loaded.
  final MessageView? Function(String messageId) after;

  /// Told why a voice message cannot be heard.
  final ValueChanged<UsirError> onError;

  /// How long the user waits for one that they want to hear. What comes later
  /// does not start to speak all of a sudden.
  static const patience = Duration(seconds: 10);

  /// The message that plays, or will as soon as it is here.
  String? get messageId => _messageId;
  String? _messageId;

  /// Plays it; null until it is here.
  VoicePlayer? get player => _player;
  VoicePlayer? _player;

  late SystemServices _system;

  /// Runs while the user waits.
  Timer? _waiting;

  /// What the message said about its file before that was asked for.
  AttachmentState? _before;

  /// Tells it from another one that takes its place.
  bool _isVouchedFor = true;
  bool _opening = false;

  /// Counts what was played: only the last one counts.
  int _turn = 0;

  /// Plays the voice message [message] with [system], or pauses it when it
  /// plays.
  void play(SystemServices system, MessageView message) {
    _system = system;
    if (message.messageId == _messageId) {
      switch (_player?.state.value) {
        case VoicePlayerState.playing:
          return _player!.pause();
        case VoicePlayerState.paused:
          return _player!.play();
        case VoicePlayerState.preparing || VoicePlayerState.ended:
          return;
        case VoicePlayerState.failed:
          // Once more.
          break;
        case null:
          if (_waiting != null) _wait();
          return;
      }
    }
    _start(message);
  }

  /// Pauses what plays, and waits for nothing any more.
  void pause() {
    switch (_player?.state.value) {
      case VoicePlayerState.playing:
        _player!.pause();
      case VoicePlayerState.preparing || null:
        stop();
      case VoicePlayerState.paused ||
          VoicePlayerState.ended ||
          VoicePlayerState.failed:
        break;
    }
  }

  /// Plays nothing any more.
  void stop() {
    if (_messageId == null) return;
    _close();
    notifyListeners();
  }

  /// The messages have changed, or others are loaded.
  void look() {
    final id = _messageId;
    if (id == null) return;
    final message = find(id);
    if (message == null) {
      // What plays goes on while the user reads somewhere else.
      if (_player == null && !_opening) stop();
      return;
    }
    // It was recalled, or this is another one.
    if (message.content is! MessageContent_Voice ||
        isVouchedFor(message) != _isVouchedFor) {
      return stop();
    }
    if (_player == null && !_opening) _goOn(message);
  }

  void _start(MessageView message) {
    _close();
    _messageId = message.messageId;
    _isVouchedFor = isVouchedFor(message);
    final state = _stateOf(message);
    if (state is AttachmentState_Local) {
      unawaited(_open());
    } else {
      _wait();
      if (state is! AttachmentState_Transferring) {
        _before = state;
        unawaited(_fetch());
      }
    }
    notifyListeners();
  }

  void _wait() {
    _waiting?.cancel();
    _waiting = Timer(patience, stop);
  }

  AttachmentState? _stateOf(MessageView message) => switch (message.content) {
    MessageContent_Voice(:final file) => stateHere(message, file, source()),
    _ => null,
  };

  /// The file of the message that the user waits for gets on.
  void _goOn(MessageView message) {
    final state = _stateOf(message);
    if (state == _before) return;
    _before = null;
    switch (state) {
      case AttachmentState_Local():
        unawaited(_open());
      case AttachmentState_Transferring():
        return;
      default:
        // The message says why it does not come.
        stop();
    }
  }

  Future<void> _fetch() async {
    final turn = _turn;
    try {
      await _conversation.download(messageId: _messageId!);
    } on UsirError catch (error) {
      if (turn == _turn) _fail(error);
    }
  }

  Future<void> _open() async {
    final turn = _turn;
    _waiting?.cancel();
    _waiting = null;
    _opening = true;
    try {
      final sound = await _conversation.media(messageId: _messageId!);
      if (turn != _turn) return;
      _opening = false;
      _player = _system.openVoice(sound)..state.addListener(_onPlayer);
      notifyListeners();
    } on UsirError catch (error) {
      if (turn == _turn) _fail(error);
    }
  }

  void _fail(UsirError error) {
    stop();
    onError(error);
  }

  void _onPlayer() {
    if (_player?.state.value == VoicePlayerState.ended) {
      final turn = _turn;
      // Not from within what the player tells: it is closed then.
      scheduleMicrotask(() {
        if (turn == _turn) _onEnd();
      });
    }
    notifyListeners();
  }

  /// Goes on with the next message when that is a voice message too: people
  /// say long things in several.
  void _onEnd() {
    final ended = find(_messageId!);
    final next = after(_messageId!);
    if (ended != null &&
        !ended.outgoing &&
        next != null &&
        !next.outgoing &&
        (_stateOf(next) is AttachmentState_Local ||
            _stateOf(next) is AttachmentState_Remote ||
            _stateOf(next) is AttachmentState_Transferring)) {
      _start(next);
    } else {
      stop();
    }
  }

  void _close() {
    _turn++;
    _waiting?.cancel();
    _waiting = null;
    _player
      ?..state.removeListener(_onPlayer)
      ..close();
    _player = null;
    _messageId = null;
    _before = null;
    _opening = false;
  }

  @override
  void dispose() {
    _close();
    super.dispose();
  }
}
