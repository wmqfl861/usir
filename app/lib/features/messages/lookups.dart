// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../shell/core_values.dart';

/// Builds on one private chat, and again whenever it changes.
class ChatValue extends StatelessWidget {
  const ChatValue({super.key, required this.chatId, required this.builder});

  /// The chat.
  final String chatId;

  /// Builds on the chat. It gets null while [loaded] is false, and also when
  /// the chat is not in the list, such as after it was deleted.
  final Widget Function(
    BuildContext context,
    ChatSummary? chat, {
    required bool loaded,
  })
  builder;

  @override
  Widget build(BuildContext context) => CoreList<ChatSummary, ChatListDiff>(
    stream: (core) => core.chats().chatList(),
    apply: applyChatChange,
    builder: (context, chats) => builder(
      context,
      chats?.where((chat) => chat.chatId == chatId).firstOrNull,
      loaded: chats != null,
    ),
  );
}

/// Builds on the name of a community of the user, or on null while the app
/// does not know it.
class CommunityNameValue extends StatelessWidget {
  const CommunityNameValue({
    super.key,
    required this.communityId,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Builds on its name.
  final Widget Function(BuildContext context, String? name) builder;

  @override
  Widget build(BuildContext context) =>
      CoreList<CommunityView, CommunityListDiff>(
        stream: (core) => core.communities().communityList(),
        apply: applyCommunityChange,
        builder: (context, communities) =>
            builder(context, nameOfCommunity(communities, communityId)),
      );
}

/// The name of the community [id] in the user's list, if it is in there and
/// has one.
String? nameOfCommunity(List<CommunityView>? communities, String id) {
  final name = communities
      ?.where((community) => community.communityId == id)
      .firstOrNull
      ?.name
      .trim();
  return name == null || name.isEmpty ? null : name;
}

/// Builds on whether the account can only be read now, for example because
/// it moved on to another phone: then nothing that needs a server works.
class ReadOnlyValue extends StatelessWidget {
  const ReadOnlyValue({super.key, required this.builder});

  /// Builds on whether it is so.
  final Widget Function(BuildContext context, bool readOnly) builder;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) =>
        builder(context, session?.phase == SessionPhase.readOnly),
  );
}
