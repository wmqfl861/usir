// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import 'notice_entries.dart';

/// Builds on how much waits for the user on the Messages page: the unread
/// messages of the private chats that are not muted, and the notices.
class MessagesWaiting extends StatelessWidget {
  const MessagesWaiting({super.key, required this.builder});

  /// Builds on the number, which is 0 until it is known.
  final Widget Function(BuildContext context, int count) builder;

  @override
  Widget build(BuildContext context) => ChatsAndNotices(
    builder: (context, chats, notices) {
      var count = notices.length;
      for (final chat in chats ?? const <ChatSummary>[]) {
        if (!chat.muted) count += chat.unreadCount;
      }
      return builder(context, count);
    },
  );
}
