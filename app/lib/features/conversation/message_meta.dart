// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'message_texts.dart';

/// The small line of a message: when it was sent, how it travelled, and how
/// far one of the user's own is.
class MessageMeta extends StatelessWidget {
  const MessageMeta({super.key, required this.message, this.dated = false});

  /// The message.
  final MessageView message;

  /// Whether the time needs the date.
  final bool dated;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final time = DateTime.fromMillisecondsSinceEpoch(message.sentAtMs);
    final path = message.path;
    final sending = message.sending;
    return Wrap(
      alignment: WrapAlignment.end,
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: Gaps.s,
      children: [
        Text(
          dated ? fullTime(context, time) : timeOfDay(context, time),
          style: Theme.of(context).textTheme.labelSmall!
              .copyWith(color: colors.muted),
        ),
        if (path != null)
          _Mark(
            key: Key('path.${path.name}'),
            icon: path.icon,
            label: path.label(context),
            ink: colors.muted,
          ),
        if (sending != null)
          _Mark(
            key: const Key('message.state'),
            icon: sending.icon,
            label: sending.label(context),
            ink: sending.tone?.ink(colors) ?? colors.muted,
          ),
      ],
    );
  }
}

class _Mark extends StatelessWidget {
  const _Mark({
    super.key,
    required this.icon,
    required this.label,
    required this.ink,
  });

  final IconData icon;
  final String label;
  final Color ink;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 2,
    children: [
      Icon(icon, size: 13, color: ink),
      Flexible(
        child: Text(
          label,
          style: Theme.of(context).textTheme.labelSmall!.copyWith(color: ink),
        ),
      ),
    ],
  );
}
