// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../scan/scan_page.dart';
import 'chat_row.dart';
import 'l10n/messages_localizations.dart';
import 'notice_entries.dart';
import 'notices_page.dart';
import 'private_chat_page.dart';
import 'start_chat_page.dart';

/// The Messages tab: what waits for the user, on one row that opens it, and
/// the private chats, the one with the latest activity first.
class MessagesPage extends StatelessWidget {
  const MessagesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ReadOnlyValue(
      builder: (context, readOnly) {
        final start = readOnly
            ? null
            : () => openPage(context, const StartChatPage());
        return UsirPage.custom(
          title: texts.messagesTitle,
          actions: [
            ScanButton(enabled: !readOnly),
            IconButton(
              key: const Key('messages.start'),
              tooltip: texts.messagesStart,
              icon: const Icon(Icons.add_comment_outlined),
              onPressed: start,
            ),
          ],
          banner: const AccountBanner(onFirstTab: true),
          body: ChatsAndNotices(
            builder: (context, chats, notices) {
              if (chats == null) return const PageLoading();
              // The requests that wait for an answer are notices.
              final shown = [
                for (final chat in chats)
                  if (chat.state != ChatState.incoming) chat,
              ];
              if (shown.isEmpty && notices.isEmpty) {
                return PagePlaceholder(
                  icon: Icons.chat_bubble_outline,
                  title: texts.messagesEmpty,
                  text: texts.messagesEmptyHint,
                  action: UsirButton(
                    key: const Key('messages.startFirst'),
                    label: texts.messagesStart,
                    expand: false,
                    onPressed: start,
                  ),
                );
              }
              return _ChatList(chats: shown, notices: notices);
            },
          ),
        );
      },
    );
  }
}

class _ChatList extends StatelessWidget {
  const _ChatList({required this.chats, required this.notices});

  final List<ChatSummary> chats;
  final List<NoticeEntry> notices;

  @override
  Widget build(BuildContext context) {
    final notice = notices.firstOrNull;
    return ContentWidth(
      child: CustomScrollView(
        slivers: [
          if (notice != null)
            SliverPadding(
              padding: const EdgeInsets.only(bottom: Gaps.s),
              sliver: SliverToBoxAdapter(
                child: _NoticesRow(latest: notice, count: notices.length),
              ),
            ),
          SliverList.separated(
            itemCount: chats.length,
            itemBuilder: (context, index) {
              final chat = chats[index];
              return ChatRow(
                key: Key('chat.${chat.chatId}'),
                chat: chat,
                onTap: () =>
                    openPage(context, PrivateChatPage(chatId: chat.chatId)),
              );
            },
            separatorBuilder: (context, index) => const ListRowDivider(),
          ),
        ],
      ),
    );
  }
}

class _NoticesRow extends StatelessWidget {
  const _NoticesRow({required this.latest, required this.count});

  final NoticeEntry latest;
  final int count;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ListRow(
      key: const Key('messages.notices'),
      leading: const RowIcon(icon: Icons.notifications_none),
      title: texts.messagesNotices,
      wholeTitle: true,
      time: listTime(context, DateTime.fromMillisecondsSinceEpoch(latest.atMs)),
      line: TextSpan(text: latest.summary(context)),
      badge: CountBadge(
        count: count,
        semanticLabel: texts.messagesNoticeCount(count),
      ),
      onTap: () => openPage(context, const NoticesPage()),
    );
  }
}
