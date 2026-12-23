// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/conversation_localizations.dart';
import 'message_files.dart';
import 'message_texts.dart';
import 'voice_recording.dart';
import 'waveform.dart';

/// Shows [recording], which goes on or has ended, until the user sends it or
/// throws it away. It takes care of the recording from then on, and of
/// [sending], the way that has failed already, if there is one.
Future<void> showVoiceDialog(
  BuildContext context, {
  required VoiceRecording recording,
  UserAction? sending,
  required DescribeError describe,
  required Future<void> Function(NewContent content) send,
}) => showDialog<void>(
  context: context,
  barrierDismissible: false,
  builder: (context) => _VoiceDialog(
    recording: recording,
    sending: sending ?? UserAction(),
    describe: describe,
    send: send,
  ),
);

class _VoiceDialog extends StatefulWidget {
  const _VoiceDialog({
    required this.recording,
    required this.sending,
    required this.describe,
    required this.send,
  });

  final VoiceRecording recording;
  final UserAction sending;
  final DescribeError describe;
  final Future<void> Function(NewContent content) send;

  @override
  State<_VoiceDialog> createState() => _VoiceDialogState();
}

class _VoiceDialogState extends State<_VoiceDialog> {
  VoiceRecording get _recording => widget.recording;
  UserAction get _sending => widget.sending;
  bool _sent = false;

  @override
  void dispose() {
    // What is on its way is thrown away when it does not go.
    if (!_sent && !_sending.running) unawaited(_recording.discard());
    _recording.dispose();
    _sending.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    _sent = await _sending.run(() => _recording.send(widget.send));
    if (mounted) {
      if (_sent) closePageOf<void>(context);
    } else if (!_sent) {
      unawaited(_recording.discard());
    }
  }

  @override
  Widget build(BuildContext context) => KeepScreenOn(
    child: ListenableBuilder(
      listenable: Listenable.merge([_recording, _sending]),
      builder: (context, _) => AlertDialog(
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: Gaps.m,
          children: [
            HeardVoice(recording: _recording),
            if (_sending.error case final error?)
              ErrorNotice(error: error, text: widget.describe(context, error)),
          ],
        ),
        actionsOverflowButtonSpacing: Gaps.xs,
        actions: [
          UsirButton(
            key: const Key('voice.discard'),
            label: MaterialLocalizations.of(context).cancelButtonLabel,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: _sending.running
                ? null
                : () => closePageOf<void>(context),
          ),
          UsirButton(
            key: const Key('voice.send'),
            label: ConversationLocalizations.of(context).conversationSend,
            expand: false,
            busy: _sending.running,
            onPressed: _recording.length > Duration.zero ? _send : null,
          ),
        ],
      ),
    ),
  );
}

/// What the phone has heard so far: how loud it was, how long it is, and what
/// happens [next].
class HeardVoice extends StatelessWidget {
  const HeardVoice({super.key, required this.recording, this.next, this.ink});

  /// The recording.
  final VoiceRecording recording;

  /// What the user does next; null for a recording that goes on without them.
  final String? next;

  /// Another colour than usual.
  final Color? ink;

  /// From when on it says how much time is left.
  static const _soonFull = Duration(seconds: 50);

  static const _bars = Size(200, 48);

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final theme = Theme.of(context).textTheme;
    final colors = UsirColors.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      spacing: Gaps.m,
      children: [
        Waveform(values: _latest, ink: ink ?? colors.accent, size: _bars),
        Text(
          voiceLength(recording.length.inMilliseconds, begun: true),
          style: theme.titleLarge,
        ),
        Semantics(
          // Not before: the microphone would hear a screen reader.
          liveRegion: recording.full || recording.brokenOff,
          child: Text(
            [?_state(texts), ?next].join('\n'),
            textAlign: TextAlign.center,
            style: theme.bodyMedium!.copyWith(color: ink ?? colors.muted),
          ),
        ),
      ],
    );
  }

  /// What it heard in the last seconds, which moves to the left.
  List<int> get _latest {
    final loudness = recording.loudness;
    final room = _bars.width ~/ Waveform.step;
    final shown = math.min(loudness.length, room);
    return [
      for (var left = room - shown; left > 0; left--) 0,
      ...loudness.skip(loudness.length - shown),
    ];
  }

  String? _state(ConversationLocalizations texts) {
    if (recording.brokenOff) return texts.conversationVoiceBrokenOff;
    const longest = VoiceRecording.longest;
    if (recording.full) return texts.conversationVoiceFull(longest.inSeconds);
    if (recording.length >= _soonFull) {
      final left = longest - recording.length;
      return texts.conversationVoiceLeft((left.inMilliseconds / 1000).ceil());
    }
    return next == null ? texts.conversationVoiceRecording : null;
  }
}
