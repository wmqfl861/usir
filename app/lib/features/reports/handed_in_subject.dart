// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import '../communities/community_parts.dart';
import '../communities/community_value.dart';
import '../messages/chat_texts.dart';
import 'l10n/reports_localizations.dart';

/// What the phone knows of the communities and the private chats that the
/// user reported to the operators. The server only names them.
@immutable
class KnownSubjects {
  const KnownSubjects({required this.communities, required this.chats});

  /// The communities in the user's list.
  final List<CommunityView> communities;

  /// The private chats of the account.
  final List<ChatSummary> chats;

  /// The community [id], if it is in the list.
  CommunityView? community(String id) =>
      communities.where((community) => community.communityId == id).firstOrNull;

  /// The private chat [id], if it is still on the phone.
  ChatSummary? chat(String? id) =>
      id == null ? null : chats.where((chat) => chat.chatId == id).firstOrNull;

  /// What the app calls [subject].
  String title(BuildContext context, HandedInSubject subject) {
    final texts = ReportsLocalizations.of(context);
    switch (subject) {
      case HandedInSubject_Community(:final communityId, :final serverName):
        final name = nameLine(community(communityId)?.name);
        return name == null
            ? texts.reportsCommunityOn(serverName)
            : texts.reportsCommunityNamed(name);
      case HandedInSubject_Chat(:final chatId):
        final chat = this.chat(chatId);
        return chat == null
            ? texts.reportsChatUnknown
            : texts.reportsChatWith(chatName(context, chat));
    }
  }

  /// The picture of [subject], [ListRow.leadingSize] wide.
  Widget picture(HandedInSubject subject) {
    const size = ListRow.leadingSize;
    switch (subject) {
      case HandedInSubject_Community(:final communityId):
        final community = this.community(communityId);
        return community == null
            ? CommunityAvatar(
                communityId: communityId,
                name: null,
                avatar: null,
                size: size,
              )
            : CommunityAvatar.of(community, size: size);
      case HandedInSubject_Chat(:final chatId):
        final chat = this.chat(chatId);
        return chat == null
            ? const RowIcon(icon: Icons.chat_bubble_outline)
            : ChatAvatar(chat: chat, size: size);
    }
  }
}

/// Builds on what the phone knows of what the user reported, and again when
/// that changes; on null until it is there.
class KnownSubjectsValue extends StatelessWidget {
  const KnownSubjectsValue({super.key, required this.builder});

  /// Builds on it.
  final Widget Function(BuildContext context, KnownSubjects? known) builder;

  @override
  Widget build(BuildContext context) => CommunitiesValue(
    builder: (context, communities) => CoreList<ChatSummary, ChatListDiff>(
      stream: (core) => core.chats().chatList(),
      apply: applyChatChange,
      builder: (context, chats) => builder(
        context,
        communities == null || chats == null
            ? null
            : KnownSubjects(communities: communities, chats: chats),
      ),
    ),
  );
}
