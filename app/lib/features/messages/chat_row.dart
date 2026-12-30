// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../common/common.dart';
import '../conversation/message_texts.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';

/// One private chat in the list of the Messages page: the peer, the latest
/// message and how it travelled, what has not been read, and what is wrong.
class ChatRow extends StatelessWidget {
  const ChatRow({super.key, required this.chat, required this.onTap});

  /// The chat.
  final ChatSummary chat;

  /// Opens it.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final colors = UsirColors.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!;
    final sentAt = chat.lastMessage?.sentAtMs ?? chat.request?.sentAtMs;
    final tags = [
      if (chat.state == ChatState.peerLeft)
        switch (chat.ended) {
          null => texts.messagesPeerLeft,
          ChatEnd.serverBlocked => texts.messagesEnded,
        },
      if (chat.blocked) texts.messagesBlocked,
    ];
    return ListRow(
      leading: ChatAvatar(chat: chat, size: ListRow.leadingSize),
      title: chatName(context, chat),
      time: sentAt == null
          ? null
          : listTime(context, DateTime.fromMillisecondsSinceEpoch(sentAt)),
      line: _line(context),
      // Not a message, but how things stand.
      wholeLine: const [
        ChatState.requested,
        ChatState.declined,
      ].contains(chat.state),
      badge: chat.muted || chat.unreadCount > 0
          ? UnreadBadge(
              count: chat.unreadCount,
              semanticLabel: texts.messagesUnread(chat.unreadCount),
              muted: chat.muted,
              mutedLabel: texts.messagesMuted,
            )
          : null,
      below: [
        if (chat.alerts.firstOrNull case final alert?)
          Text(
            alert.title(context),
            style: style.copyWith(color: alert.tone.ink(colors)),
          ),
        if (tags.isNotEmpty)
          Wrap(
            spacing: Gaps.s,
            runSpacing: Gaps.xs,
            children: [for (final tag in tags) Tag(label: tag)],
          ),
      ],
      onTap: onTap,
    );
  }

  InlineSpan? _line(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    switch (chat.state) {
      case ChatState.requested:
        return TextSpan(text: texts.messagesRequested);
      case ChatState.declined:
        return TextSpan(
          text: switch (chat.ended) {
            null => texts.messagesDeclined,
            ChatEnd.serverBlocked => texts.messagesServerBlocked,
          },
        );
      case ChatState.incoming || ChatState.active || ChatState.peerLeft:
        break;
    }
    final last = chat.lastMessage;
    if (last == null) return null;
    return TextSpan(
      children: [
        // A recalled message is gone, however it travelled, and only
        // messages of this phone wait.
        if (last.kind != PreviewKind.recalled &&
            (last.path != null || last.outgoing)) ...[
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: Padding(
              padding: const EdgeInsetsDirectional.only(end: 2),
              child: Icon(
                last.path.icon,
                size: 14,
                color: UsirColors.of(context).muted,
              ),
            ),
          ),
          TextSpan(text: '${last.path.label(context)} · '),
        ],
        TextSpan(text: previewText(context, last)),
      ],
    );
  }
}
