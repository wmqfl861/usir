// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../community_admin/applications_page.dart';
import '../conversation/message_texts.dart';
import '../me/own_announcements_page.dart';
import '../reports/received_reports_page.dart';
import '../reports/sent_reports_page.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'notice_entries.dart';
import 'private_chat_page.dart';
import 'request_page.dart';

/// What waits for the user, the latest first: requests for private chats,
/// applications and reports in the communities they manage, reports of
/// theirs that nobody confirmed, changed identities, and announcements.
class NoticesPage extends StatelessWidget {
  const NoticesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return UsirPage.custom(
      title: texts.messagesNotices,
      body: ChatsAndNotices(
        builder: (context, chats, notices) {
          if (chats == null) return const PageLoading();
          if (notices.isEmpty) {
            return PagePlaceholder(
              icon: Icons.notifications_none,
              title: texts.messagesNoNotices,
              text: texts.messagesNoNoticesHint,
            );
          }
          return ContentWidth(
            child: ListView.separated(
              itemCount: notices.length,
              itemBuilder: (context, index) => _NoticeRow(notices[index]),
              separatorBuilder: (context, index) => const ListRowDivider(),
            ),
          );
        },
      ),
    );
  }
}

class _NoticeRow extends StatelessWidget {
  _NoticeRow(this.entry) : super(key: Key('notice.${entry.id}'));

  final NoticeEntry entry;

  @override
  Widget build(BuildContext context) {
    final chat = entry.chat;
    final about = entry.about(context);
    final note = switch (entry.kind) {
      NoticeKind.dmRequest => chat?.request?.note?.trim() ?? '',
      _ => '',
    };
    return ListRow(
      leading: switch (entry.kind) {
        NoticeKind.dmRequest when chat != null => ChatAvatar(chat: chat),
        NoticeKind.dmRequest => const RowIcon(icon: Icons.person_outline),
        NoticeKind.joinRequest => const RowIcon(
          icon: Icons.person_add_alt_outlined,
        ),
        NoticeKind.report || NoticeKind.reportUnanswered => const RowIcon(
          icon: Icons.flag_outlined,
          tone: Tone.warning,
        ),
        NoticeKind.identityChanged => const RowIcon(
          icon: Icons.gpp_maybe_outlined,
          tone: Tone.warning,
        ),
        NoticeKind.operatorAnnouncement => const RowIcon(
          icon: Icons.campaign_outlined,
        ),
      },
      title: entry.title(context),
      wholeTitle: true,
      time: listTime(context, DateTime.fromMillisecondsSinceEpoch(entry.atMs)),
      line: about == null
          ? null
          : TextSpan(
              text: note.isEmpty
                  ? about
                  : MessagesLocalizations.of(context)
                        .messagesNoticeAbout(about, oneLine(note)),
            ),
      onTap: switch (entry.kind) {
        NoticeKind.dmRequest => () => openPage(
          context,
          RequestPage(chatId: entry.subjectId),
        ),
        NoticeKind.identityChanged when chat != null => () => openPage(
          context,
          PrivateChatPage(chatId: chat.chatId),
        ),
        NoticeKind.joinRequest => () => openPage(
          context,
          ApplicationsPage(communityId: entry.subjectId),
        ),
        NoticeKind.operatorAnnouncement => () => openPage(
          context,
          const OwnAnnouncementsPage(),
        ),
        NoticeKind.report => () => openPage(
          context,
          ReceivedReportsPage(communityId: entry.subjectId),
        ),
        NoticeKind.reportUnanswered => () => openPage(
          context,
          SentReportsPage(communityId: entry.subjectId),
        ),
        NoticeKind.identityChanged => null,
      },
    );
  }
}
