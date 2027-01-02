// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../shell/core_values.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';

/// Something in the notice area of the Messages page that waits for the
/// user.
class NoticeEntry {
  const NoticeEntry({
    required this.id,
    required this.kind,
    required this.subjectId,
    required this.atMs,
    this.chat,
    this.communityName,
  });

  /// Stays the same as long as the notice is there.
  final String id;

  /// What it is about.
  final NoticeKind kind;

  /// The chat or the community it concerns; empty for the user's reports to
  /// operators.
  final String subjectId;

  /// When it came, milliseconds since the Unix epoch.
  final int atMs;

  /// The chat it concerns, when it is about one.
  final ChatSummary? chat;

  /// The name of the community it concerns, when the app knows it.
  final String? communityName;

  /// What kind of notice it is, in a word or two.
  String title(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (kind) {
      NoticeKind.dmRequest => texts.messagesNoticeRequest,
      NoticeKind.joinRequest => texts.messagesNoticeApplication,
      NoticeKind.report => texts.messagesNoticeReport,
      NoticeKind.reportUnanswered => texts.messagesNoticeReportUnanswered,
      NoticeKind.identityChanged => texts.messagesNoticeIdentity,
      NoticeKind.reportDecided => texts.messagesNoticeReportDecided,
    };
  }

  /// The person or the community it is about, when the app knows them.
  String? about(BuildContext context) => switch (chat) {
    final chat? => chatName(context, chat),
    null => communityName,
  };

  /// Both on one line.
  String summary(BuildContext context) => switch (about(context)) {
    final about? => MessagesLocalizations.of(
      context,
    ).messagesNoticeAbout(title(context), about),
    null => title(context),
  };

  /// The entries for what the core library reports, the latest first.
  ///
  /// The requests come from the list of chats, which has every request that
  /// waits: one can neither be missing here nor stay after it was answered.
  /// The accounts that the user blocked are left out.
  static List<NoticeEntry> of({
    required List<Notice> notices,
    required List<ChatSummary> chats,
    required List<CommunityView> communities,
  }) {
    final requestedAt = {
      for (final notice in notices)
        if (notice.kind == NoticeKind.dmRequest)
          notice.subjectId: notice.createdAtMs,
    };
    final byId = {for (final chat in chats) chat.chatId: chat};
    return [
      for (final chat in chats)
        if (chat.state == ChatState.incoming && !chat.blocked)
          NoticeEntry(
            id: 'request:${chat.chatId}',
            kind: NoticeKind.dmRequest,
            subjectId: chat.chatId,
            atMs: requestedAt[chat.chatId] ?? chat.request?.sentAtMs ?? 0,
            chat: chat,
          ),
      for (final notice in notices)
        if (notice.kind != NoticeKind.dmRequest)
          NoticeEntry(
            id: notice.id,
            kind: notice.kind,
            subjectId: notice.subjectId,
            atMs: notice.createdAtMs,
            chat: byId[notice.subjectId],
            communityName: nameOfCommunity(communities, notice.subjectId),
          ),
    ]..sort((a, b) => b.atMs.compareTo(a.atMs));
  }
}

/// Builds on the private chats and the notices, which belong together: a
/// request is in both.
class ChatsAndNotices extends StatelessWidget {
  const ChatsAndNotices({super.key, required this.builder});

  /// Builds on both, or on null until both are there.
  final Widget Function(
    BuildContext context,
    List<ChatSummary>? chats,
    List<NoticeEntry> notices,
  )
  builder;

  @override
  Widget build(BuildContext context) => CoreList<ChatSummary, ChatListDiff>(
    stream: (core) => core.chats().chatList(),
    apply: applyChatChange,
    builder: (context, chats) => CoreValue(
      stream: (core) => core.notices(),
      builder: (context, notices) => CoreList<CommunityView, CommunityListDiff>(
        stream: (core) => core.communities().communityList(),
        apply: applyCommunityChange,
        builder: (context, communities) => chats == null || notices == null
            ? builder(context, null, const [])
            : builder(
                context,
                chats,
                NoticeEntry.of(
                  notices: notices,
                  chats: chats,
                  // Only for their names, so nothing waits for them.
                  communities: communities ?? const [],
                ),
              ),
      ),
    ),
  );
}
