// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'conversation_host.dart';
import 'l10n/conversation_localizations.dart';
import 'thumbnail.dart';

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
  /// Counts the times that the user tried.
  int _attempt = 0;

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
    final gone = file.state is AttachmentState_Gone;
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
                  image: Thumbnail(
                    conversation: host.conversation,
                    conversationId: host.conversationId,
                    messageId: widget.message.messageId,
                  ),
                  fit: BoxFit.cover,
                  excludeFromSemantics: true,
                  gaplessPlayback: true,
                  frameBuilder: (context, child, frame, atOnce) => frame == null
                      ? Icon(Icons.image_outlined, color: colors.outline)
                      : _Tappable(
                          label: ConversationLocalizations.of(context)
                              .conversationImageLabel,
                          onTap: () => host.openImage(widget.message),
                          child: child,
                        ),
                  errorBuilder: (context, error, stack) => _Failed(
                    gone: gone,
                    onRetry: () => setState(() => _attempt++),
                  ),
                ),
                if (file.state is AttachmentState_Transferring)
                  IgnorePointer(
                    child: Center(
                      child: TransferValue(
                        conversation: host.conversation,
                        messageId: widget.message.messageId,
                        builder: (context, progress) =>
                            TransferWheel(progress: progress),
                      ),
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
class _Failed extends StatelessWidget {
  const _Failed({required this.gone, required this.onRetry});

  final bool gone;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final content = Center(
      child: Padding(
        padding: const EdgeInsets.all(Gaps.s),
        child: Text(
          gone ? texts.conversationImageGone : texts.conversationImageFailed,
          textAlign: TextAlign.center,
          overflow: TextOverflow.fade,
          style: Theme.of(context).textTheme.bodySmall!
              .copyWith(color: colors.muted),
        ),
      ),
    );
    return gone
        ? content
        : Material(
            type: MaterialType.transparency,
            child: InkWell(
              key: const Key('message.imageRetry'),
              onTap: onRetry,
              child: content,
            ),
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

/// A voice message: how loud it is over its length, and how long.
class MessageVoice extends StatelessWidget {
  const MessageVoice({super.key, required this.content});

  /// The content of the message.
  final MessageContent_Voice content;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final length = voiceLength(content.durationMs);
    return Semantics(
      label: ConversationLocalizations.of(context)
          .conversationVoiceLabel(length),
      excludeSemantics: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.s,
        children: [
          Icon(Icons.mic_none, color: colors.accent),
          Flexible(
            child: CustomPaint(
              size: const Size(140, 28),
              painter: _Waveform(content.waveform, colors.accent),
            ),
          ),
          Text(length, style: Theme.of(context).textTheme.bodyMedium),
        ],
      ),
    );
  }
}

/// The length of a voice message, such as 1:05.
String voiceLength(int? milliseconds) {
  if (milliseconds == null) return '–:––';
  // Half a second is not nothing.
  final seconds = math.max(1, (milliseconds / 1000).round());
  return '${seconds ~/ 60}:${'${seconds % 60}'.padLeft(2, '0')}';
}

class _Waveform extends CustomPainter {
  const _Waveform(this.values, this.ink);

  /// From 0 to 100.
  final Uint8List values;
  final Color ink;

  static const _bar = 2.5;
  static const _step = 4.0;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = ink
      ..strokeWidth = _bar
      ..strokeCap = StrokeCap.round;
    final bars = size.width ~/ _step;
    for (var bar = 0; bar < bars; bar++) {
      final value = values.isEmpty ? 0 : values[bar * values.length ~/ bars];
      final height = math.max(
        1.0,
        math.min(value, 100) / 100 * (size.height - _bar),
      );
      final x = bar * _step + _bar / 2;
      canvas.drawLine(
        Offset(x, (size.height - height) / 2),
        Offset(x, (size.height + height) / 2),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_Waveform old) =>
      old.ink != ink || !listEquals(old.values, values);
}

/// A file: its name and size, how far it is, and what the user can do.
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
    final name = file.name?.trim();
    final size = file.size;
    final small = Theme.of(context).textTheme.bodySmall!
        .copyWith(color: colors.muted);
    final sizeText = Text(
      size == null ? '' : byteSize(context, size.toInt()),
      style: small,
    );
    final incoming = !message.outgoing;
    final (Widget below, Widget? button) = switch (file.state) {
      AttachmentState_Remote() => (sizeText, _download(texts)),
      AttachmentState_Transferring() => (
        TransferValue(
          conversation: host.conversation,
          messageId: message.messageId,
          builder: (context, progress) =>
              _Progress(progress: progress, style: small),
        ),
        // The user stops an own one by recalling it.
        incoming ? _cancel(texts) : null,
      ),
      AttachmentState_Paused() => (
        Text(texts.conversationPaused, style: small),
        incoming ? _cancel(texts) : null,
      ),
      AttachmentState_Local() => (sizeText, null),
      AttachmentState_Failed() => (
        Text(
          texts.conversationDownloadFailed,
          style: small.copyWith(color: colors.danger),
        ),
        _download(texts),
      ),
      AttachmentState_Gone() => (
        Text(texts.conversationFileGone, style: small),
        null,
      ),
    };
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: Gaps.s,
      children: [
        Icon(Icons.insert_drive_file_outlined, size: 32, color: colors.accent),
        Flexible(
          child: ConstrainedBox(
            constraints: const BoxConstraints(minWidth: 120),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  name == null || name.isEmpty
                      ? texts.conversationFileNameless
                      : name,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodyLarge,
                ),
                below,
              ],
            ),
          ),
        ),
        ?button,
      ],
    );
  }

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

/// How far a file is on its way.
class _Progress extends StatelessWidget {
  const _Progress({required this.progress, required this.style});

  final TaskProgress? progress;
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
          TaskProgress(stage: 'prepare') => texts.conversationPreparing,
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
