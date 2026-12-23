// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';
import 'voice_dialog.dart';
import 'voice_recording.dart';

/// Where the user speaks, in place of the field for writing. They hold it
/// down while they speak and let go to send, or slide up before to throw it
/// away. After a short tap, which is all that a screen reader can do, the
/// phone goes on listening, and the user decides in a dialog.
class VoiceBar extends StatefulWidget {
  const VoiceBar({
    super.key,
    required this.starting,
    required this.onFailed,
    required this.describe,
    required this.send,
  });

  /// Starts to record. The page around the bar shows why that failed.
  final UserAction starting;

  /// Called when it failed.
  final VoidCallback onFailed;

  /// What to tell the user about an error.
  final DescribeError describe;

  /// Hands a voice message to the core library, which owns its file from
  /// then on.
  final Future<void> Function(NewContent content) send;

  @override
  State<VoiceBar> createState() => _VoiceBarState();
}

class _VoiceBarState extends State<VoiceBar> {
  final _above = OverlayPortalController();

  /// What the user says while they hold the bar down.
  VoiceRecording? _recording;

  /// The finger that does that.
  int? _finger;

  /// Whether it has slid up, so that letting go sends nothing.
  bool _away = false;

  /// Whoever lets go before that has only tapped.
  static const _shortest = Duration(seconds: 1);

  /// How far above the bar the finger has to be.
  static const _distance = 48.0;

  @override
  void dispose() {
    if (_take() case final recording?) unawaited(recording.discard());
    super.dispose();
  }

  Future<void> _start({int? finger}) async {
    // The microphone may still be starting for one that is thrown away.
    if (_recording != null || widget.starting.running) return;
    final recording = VoiceRecording(SystemScope.of(context))
      ..addListener(_onChange);
    setState(() {
      _recording = recording;
      _finger = finger;
      _away = false;
    });
    if (finger != null) _above.show();
    final started = await widget.starting.run(recording.start);
    if (!mounted || recording != _recording) return;
    if (!started) {
      _end();
      return widget.onFailed();
    }
    unawaited(HapticFeedback.mediumImpact());
    if (_finger == null) _ask();
  }

  void _onChange() {
    // Whoever lets go then does not know that the phone has stopped
    // listening.
    if (_recording!.brokenOff) return _ask();
    setState(() {});
  }

  void _onMove(PointerMoveEvent event) {
    if (event.pointer != _finger) return;
    final bar = context.findRenderObject()! as RenderBox;
    final away = bar.globalToLocal(event.position).dy < -_distance;
    if (away != _away) setState(() => _away = away);
  }

  void _onUp(PointerUpEvent event) {
    if (event.pointer != _finger) return;
    if (_away) {
      unawaited(_end()?.discard());
    } else if (_recording!.length >= _shortest) {
      unawaited(_send());
    } else {
      _onLetGo();
    }
  }

  void _onCancel(PointerCancelEvent event) {
    if (event.pointer != _finger) return;
    // The user went back while they held the bar.
    if (!ModalRoute.isCurrentOf(context)!) {
      unawaited(_end()?.discard());
    } else {
      _onLetGo();
    }
  }

  /// The phone goes on listening without the finger.
  void _onLetGo() {
    _finger = null;
    // While it starts, that is asked as soon as it has started.
    if (_recording!.listening) _ask();
  }

  Future<void> _send() async {
    final recording = _end()!;
    final sending = UserAction();
    final sent = await sending.run(() => recording.send(widget.send));
    if (sent) {
      recording.dispose();
      sending.dispose();
    } else if (mounted) {
      // They have said it once, and need not say it again.
      _ask(recording: recording, sending: sending);
    } else {
      unawaited(recording.discard());
    }
  }

  void _ask({VoiceRecording? recording, UserAction? sending}) => unawaited(
    showVoiceDialog(
      context,
      recording: recording ?? _end()!,
      sending: sending,
      describe: widget.describe,
      send: widget.send,
    ),
  );

  /// The bar is as it was before. Gives what was recorded.
  VoiceRecording? _end() {
    _above.hide();
    late final VoiceRecording? recording;
    setState(() => recording = _take());
    return recording;
  }

  VoiceRecording? _take() {
    final recording = _recording?..removeListener(_onChange);
    _recording = null;
    _finger = null;
    _away = false;
    return recording;
  }

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final held = _finger != null;
    return OverlayPortal(
      controller: _above,
      overlayChildBuilder: _heard,
      child: Semantics(
        container: true,
        button: true,
        label: texts.conversationVoiceRecord,
        excludeSemantics: true,
        onTap: _start,
        child: Listener(
          key: const Key('input.hold'),
          behavior: HitTestBehavior.opaque,
          onPointerDown: (event) => _start(finger: event.pointer),
          onPointerMove: _onMove,
          onPointerUp: _onUp,
          onPointerCancel: _onCancel,
          child: Container(
            constraints: const BoxConstraints(minHeight: minTapHeight),
            padding: const EdgeInsets.all(Gaps.s),
            decoration: BoxDecoration(
              color: held ? colors.infoPanel : colors.surface,
              border: Border.all(color: held ? colors.accent : colors.outline),
              borderRadius: BorderRadius.circular(Corners.medium),
            ),
            child: Center(
              heightFactor: 1,
              child: Text(
                texts.conversationVoiceHold,
                textAlign: TextAlign.center,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// What the phone hears, in the middle of the page: away from the finger.
  /// Nothing else on the page takes a tap meanwhile.
  Widget _heard(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    return KeepScreenOn(
      child: AbsorbPointer(
        child: Center(
          child: Padding(
            padding: const EdgeInsets.all(Gaps.xl),
            child: Material(
              key: const Key('voice.heard'),
              color: colors.surface,
              shape: RoundedRectangleBorder(
                side: BorderSide(color: colors.outline),
                borderRadius: BorderRadius.circular(Corners.large),
              ),
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(Gaps.xl),
                child: HeardVoice(
                  recording: _recording!,
                  next: _away
                      ? texts.conversationVoiceReleaseDiscard
                      : texts.conversationVoiceReleaseSend,
                  ink: _away ? colors.danger : null,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
