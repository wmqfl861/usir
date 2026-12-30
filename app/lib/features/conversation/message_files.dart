// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/voice.dart';
import '../common/common.dart';
import 'attachments.dart';
import 'conversation_host.dart';
import 'file_names.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';
import 'outside.dart';
import 'thumbnail.dart';
import 'waveform.dart';

/// The image of a message: a small version, which a tap makes large.
class MessageImage extends StatefulWidget {
  const MessageImage({
    super.key,
    required this.message,
    required this.content,
    required this.host,
  });

  /// The message.
  final MessageView message;

  /// Its content.
  final MessageContent_Image content;

  /// The page around it.
  final ConversationHost host;

  @override
  State<MessageImage> createState() => _MessageImageState();
}

class _MessageImageState extends State<MessageImage> {
  /// Counts the times that it was asked for.
  int _attempt = 0;

  /// Whether it is gone.
  bool _gone = false;

  /// Whether all of it is here, and not only the small version.
  bool _here = false;

  Thumbnail get _thumbnail => Thumbnail.of(
    widget.message,
    conversation: widget.host.conversation,
    conversationId: widget.host.conversationId,
  );

  void _look() {
    final file = widget.content.file;
    final state = stateHere(widget.message, file, widget.host.source);
    _gone = state is AttachmentState_Gone;
    _here = state is AttachmentState_Local;
  }

  @override
  void initState() {
    super.initState();
    _look();
  }

  @override
  void didUpdateWidget(MessageImage old) {
    super.didUpdateWidget(old);
    final (wasGone, wasHere) = (_gone, _here);
    _look();
    // The same message can come again, with an image that is still there, and
    // the user can log in again. One that was sent without a small version has
    // one as soon as it is here.
    final another = isVouchedFor(old.message) != isVouchedFor(widget.message);
    if (wasGone && !_gone || _here && !wasHere || another) _attempt++;
  }

  @override
  void dispose() {
    // One that has not come yet is asked for anew when the user is back at
    // it, and comes before those that they have scrolled past since.
    final cache = PaintingBinding.instance.imageCache;
    if (cache.statusForKey(_thumbnail).pending) cache.evict(_thumbnail);
    super.dispose();
  }

  /// The place for an image of [width] and [height] pixels, before it is
  /// there: all of it in proportion, but none so small that a finger covers
  /// it, or so long that it fills the screen.
  static Size _place(int? width, int? height) {
    const most = Size(240, 300);
    const least = Size(96, 72);
    if (width == null || height == null) return const Size.square(200);
    final scale = math.min(most.width / width, most.height / height);
    return Size(
      clampDouble(width * scale, least.width, most.width),
      clampDouble(height * scale, least.height, most.height),
    );
  }

  @override
  Widget build(BuildContext context) {
    final MessageContent_Image(:file, :width, :height) = widget.content;
    final host = widget.host;
    final colors = UsirColors.of(context);
    final texts = ConversationLocalizations.of(context);
    final isComing = file.state is AttachmentState_Transferring;
    Widget opens(Widget child) => _Tappable(
      label: texts.conversationImageLabel,
      onTap: () => host.openImage(widget.message),
      child: child,
    );
    return ConstrainedBox(
      constraints: BoxConstraints.loose(_place(width, height)),
      child: AspectRatio(
        aspectRatio: _place(width, height).aspectRatio,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(Corners.small),
          child: ColoredBox(
            color: colors.page,
            child: Stack(
              fit: StackFit.expand,
              children: [
                Image(
                  key: ValueKey(_attempt),
                  image: _thumbnail,
                  fit: BoxFit.cover,
                  excludeFromSemantics: true,
                  gaplessPlayback: true,
                  frameBuilder: (context, child, frame, atOnce) =>
                      switch (frame) {
                        _? => opens(child),
                        // The wheel stands there.
                        null when isComing => opens(const SizedBox.shrink()),
                        null => Icon(
                          Icons.image_outlined,
                          color: colors.outline,
                        ),
                      },
                  errorBuilder: (context, error, stack) => switch (error) {
                    _ when _gone => _NoImage(
                      goneText(context, widget.content, host.source),
                    ),
                    _ when isComing => opens(const SizedBox.shrink()),
                    _ when hasNoPreview(error) => _NoImage(
                      texts.conversationImageNoPreview,
                      key: const Key('message.imageOpen'),
                      onTap: () => host.openImage(widget.message),
                    ),
                    _ => _NoImage(
                      texts.conversationImageFailed,
                      key: const Key('message.imageRetry'),
                      onTap: () => setState(() => _attempt++),
                    ),
                  },
                ),
                if (isComing)
                  IgnorePointer(
                    child: Center(
                      child: TransferValue(
                        conversation: host.conversation,
                        messageId: widget.message.messageId,
                        builder: (context, progress) =>
                            TransferWheel(progress: progress),
                      ),
                    ),
                  )
                else
                  IgnorePointer(
                    child: _GoesOut(
                      host: host,
                      message: widget.message,
                      child: const Center(child: TransferWheel(progress: null)),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Lies above an image and shows where it is touched.
class _Tappable extends StatelessWidget {
  const _Tappable({
    required this.label,
    required this.onTap,
    required this.child,
  });

  final String label;
  final VoidCallback onTap;
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(
    image: true,
    label: label,
    child: Stack(
      fit: StackFit.expand,
      children: [
        child,
        Material(
          type: MaterialType.transparency,
          child: InkWell(key: const Key('message.image'), onTap: onTap),
        ),
      ],
    ),
  );
}

/// In place of an image that is not there.
class _NoImage extends StatelessWidget {
  const _NoImage(this.text, {super.key, this.onTap});

  final String text;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final content = Center(
      child: Padding(
        padding: const EdgeInsets.all(Gaps.s),
        child: Text(
          text,
          textAlign: TextAlign.center,
          overflow: TextOverflow.fade,
          style: Theme.of(context).textTheme.bodySmall!
              .copyWith(color: UsirColors.of(context).muted),
        ),
      ),
    );
    if (onTap == null) return content;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(onTap: onTap, child: content),
    );
  }
}

/// How far an image is on its way, for above it.
class TransferWheel extends StatelessWidget {
  const TransferWheel({super.key, required this.progress});

  /// The latest progress; null while nobody knows.
  final TaskProgress? progress;

  @override
  Widget build(BuildContext context) => Container(
    width: 44,
    height: 44,
    padding: const EdgeInsets.all(Gaps.s),
    decoration: const BoxDecoration(
      color: Color(0x99000000),
      shape: BoxShape.circle,
    ),
    child: CircularProgressIndicator(
      value: _fraction(progress),
      strokeWidth: 3,
      color: Colors.white,
    ),
  );
}

/// A voice message: how loud it is over its length, and how long. A tap plays
/// it, and another one pauses it.
class MessageVoice extends StatelessWidget {
  const MessageVoice({
    super.key,
    required this.message,
    required this.content,
    required this.host,
  });

  /// The message.
  final MessageView message;

  /// Its content.
  final MessageContent_Voice content;

  /// The page around it.
  final ConversationHost host;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: host.voices,
    builder: (context, _) {
      final voices = host.voices;
      final heard = voices.messageId == message.messageId;
      return switch (voices.player) {
        final player? when heard => ValueListenableBuilder(
          valueListenable: player.position,
          builder: (context, position, _) =>
              _shown(context, player.state.value, position, player.length),
        ),
        // It plays as soon as it is here.
        null when heard => _shown(context, VoicePlayerState.preparing),
        _ => _shown(context, null),
      };
    },
  );

  Widget _shown(
    BuildContext context,
    VoicePlayerState? player, [
    Duration position = Duration.zero,
    Duration? length,
  ]) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final theme = Theme.of(context).textTheme;
    final state = stateHere(message, content.file, host.source);
    final gone = state is AttachmentState_Gone;
    final comes =
        state is AttachmentState_Transferring ||
        player == VoicePlayerState.preparing;
    final begun =
        player == VoicePlayerState.playing || player == VoicePlayerState.paused;
    final playing = player == VoicePlayerState.playing;
    final milliseconds = length?.inMilliseconds ?? content.durationMs;
    final (String? problem, bool bad) = switch (state) {
      _ when player == VoicePlayerState.failed => (
        texts.conversationVoiceBroken,
        true,
      ),
      AttachmentState_Gone() => (
        goneText(context, content, host.source),
        false,
      ),
      AttachmentState_Paused() => (texts.conversationPaused, false),
      AttachmentState_Failed(:final error) when !comes => (
        downloadFailedText(context, error),
        true,
      ),
      _ => (null, false),
    };
    return MergeSemantics(
      child: Semantics(
        button: !gone,
        label: texts.conversationVoiceLabel(voiceLength(content.durationMs)),
        onTapHint: gone
            ? null
            : playing
            ? texts.conversationVoicePause
            : texts.conversationVoicePlay,
        child: InkWell(
          key: const Key('message.voice'),
          onTap: gone ? null : () => host.playVoice(message),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: minTapHeight),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                ExcludeSemantics(
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: Gaps.s,
                    children: [
                      if (comes)
                        const SizedBox.square(
                          dimension: 24,
                          child: Padding(
                            padding: EdgeInsets.all(2),
                            child: CircularProgressIndicator(strokeWidth: 2),
                          ),
                        )
                      else
                        Icon(
                          gone
                              ? Icons.mic_off_outlined
                              : playing
                              ? Icons.pause
                              : Icons.play_arrow,
                          color: gone ? colors.muted : colors.accent,
                        ),
                      Flexible(
                        child: Waveform(
                          values: content.waveform,
                          ink: gone ? colors.outline : colors.accent,
                          rest: colors.outline,
                          part: begun && milliseconds != null
                              ? position.inMilliseconds /
                                    math.max(1, milliseconds)
                              : 1,
                        ),
                      ),
                      Text(
                        voiceLength(
                          begun ? position.inMilliseconds : milliseconds,
                          begun: begun,
                        ),
                        style: theme.bodyMedium,
                      ),
                    ],
                  ),
                ),
                if (problem != null)
                  Text(
                    problem,
                    style: theme.bodySmall!.copyWith(
                      color: bad ? colors.danger : colors.muted,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The length of a voice message, such as 1:05, or how much of it has gone by
/// once it has [begun].
String voiceLength(int? milliseconds, {bool begun = false}) {
  if (milliseconds == null) return '–:––';
  final seconds = begun
      ? milliseconds ~/ 1000
      // Half a second is not nothing.
      : math.max(1, (milliseconds / 1000).round());
  return '${seconds ~/ 60}:${'${seconds % 60}'.padLeft(2, '0')}';
}

/// Shows [child] while the file of [message] is on its way out of the app,
/// and [otherwise] at all other times.
class _GoesOut extends StatelessWidget {
  const _GoesOut({
    required this.host,
    required this.message,
    required this.child,
    this.otherwise = const SizedBox.shrink(),
  });

  final ConversationHost host;
  final MessageView message;
  final Widget child;
  final Widget otherwise;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: host.goesOut,
    builder: (context, messageId, _) =>
        messageId == message.messageId ? child : otherwise,
  );
}

/// A file: its name and size, how far it is, and what the user can do. A tap
/// does the next thing: it fetches the file, and then opens it.
class MessageFile extends StatelessWidget {
  const MessageFile({
    super.key,
    required this.message,
    required this.file,
    required this.host,
  });

  /// The message.
  final MessageView message;

  /// Its file.
  final AttachmentInfo file;

  /// The page around it.
  final ConversationHost host;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final size = file.size;
    final small = Theme.of(context).textTheme.bodySmall!
        .copyWith(color: colors.muted);
    final sizeText = Text(
      size == null ? '' : byteSize(context, size.toInt()),
      style: small,
    );
    // The user stops one that leaves by recalling it, and the message says
    // why it did not go.
    final leaving = isLeaving(message);
    final state = stateOf(message, file, host.source);
    final (Widget below, Widget? button) = switch (state) {
      AttachmentState_Remote() => (sizeText, _download(texts)),
      AttachmentState_Transferring() => (
        TransferValue(
          conversation: host.conversation,
          messageId: message.messageId,
          builder: (context, progress) =>
              TransferLine(progress: progress, style: small),
        ),
        leaving ? null : _cancel(texts),
      ),
      AttachmentState_Paused() => (
        Text(texts.conversationPaused, style: small),
        leaving ? null : _cancel(texts),
      ),
      AttachmentState_Local() => (sizeText, null),
      AttachmentState_Failed() when leaving => (sizeText, null),
      AttachmentState_Failed(:final error) => (
        Text(
          downloadFailedText(context, error),
          style: small.copyWith(color: colors.danger),
        ),
        _download(texts),
      ),
      AttachmentState_Gone() => (
        Text(goneText(context, message.content, host.source), style: small),
        null,
      ),
    };
    final (
      String? hint,
      void Function(MessageView message)? next,
    ) = switch (state) {
      AttachmentState_Local() => (
        mayOpen(message) ? texts.conversationOpen : texts.conversationSave,
        host.openFile,
      ),
      AttachmentState_Remote() || AttachmentState_Failed() when !leaving => (
        texts.conversationDownload,
        host.download,
      ),
      _ => (null, null),
    };
    return Semantics(
      button: next != null,
      onTapHint: hint,
      child: InkWell(
        key: const Key('message.file'),
        onTap: next == null ? null : () => next(message),
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: minTapHeight),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: Gaps.s,
            children: [
              _GoesOut(
                host: host,
                message: message,
                otherwise: Icon(
                  fileIcon(file.name),
                  size: _iconSize,
                  color: colors.accent,
                ),
                child: const SizedBox.square(
                  dimension: _iconSize,
                  child: Padding(
                    padding: EdgeInsets.all(Gaps.xs),
                    child: CircularProgressIndicator(strokeWidth: 3),
                  ),
                ),
              ),
              Flexible(
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minWidth: 120),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      FileName(name: file.name, maxLines: 3),
                      below,
                    ],
                  ),
                ),
              ),
              ?button,
            ],
          ),
        ),
      ),
    );
  }

  static const _iconSize = 32.0;

  Widget _download(ConversationLocalizations texts) => IconButton(
    key: const Key('message.download'),
    tooltip: texts.conversationDownload,
    icon: const Icon(Icons.download),
    onPressed: () => host.download(message),
  );

  Widget _cancel(ConversationLocalizations texts) => IconButton(
    key: const Key('message.cancelDownload'),
    tooltip: texts.conversationStopDownload,
    icon: const Icon(Icons.close),
    onPressed: () => host.cancelDownload(message),
  );
}

/// How far a file is on its way, and how much of it that is.
class TransferLine extends StatelessWidget {
  const TransferLine({super.key, required this.progress, required this.style});

  /// The latest progress; null while nobody knows.
  final TaskProgress? progress;

  /// How the numbers look.
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    String size(BigInt bytes) => byteSize(context, bytes.toInt());
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Gaps.xs,
      children: [
        LinearProgressIndicator(
          value: _fraction(progress),
          minHeight: 4,
          borderRadius: BorderRadius.circular(2),
          backgroundColor: UsirColors.of(context).line,
        ),
        Text(switch (progress) {
          null => '',
          TaskProgress(:final done, total: null) => size(done),
          TaskProgress(:final done, :final total?) =>
            texts.conversationProgress(size(done), size(total)),
        }, style: style),
      ],
    );
  }
}

/// How much of it is done, from 0 to 1; `null` while nobody knows.
double? _fraction(TaskProgress? progress) {
  final total = progress?.total;
  if (progress == null || total == null || total <= BigInt.zero) return null;
  return clampDouble(progress.done / total, 0, 1);
}

/// Builds on how far the attachment of a message is, while it is on its way.
class TransferValue extends StatefulWidget {
  const TransferValue({
    super.key,
    required this.conversation,
    required this.messageId,
    required this.builder,
  });

  /// The conversation.
  final Conversation conversation;

  /// The message.
  final String messageId;

  /// Builds on the latest progress, or on null before the first.
  final Widget Function(BuildContext context, TaskProgress? progress) builder;

  @override
  State<TransferValue> createState() => _TransferValueState();
}

class _TransferValueState extends State<TransferValue> {
  late final _progress = widget.conversation.transferProgress(
    messageId: widget.messageId,
  );

  @override
  Widget build(BuildContext context) => StreamBuilder(
    stream: _progress,
    builder: (context, snapshot) => widget.builder(context, snapshot.data),
  );
}
