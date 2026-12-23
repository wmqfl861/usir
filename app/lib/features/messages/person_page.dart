// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import 'compose_request_page.dart';
import 'contact_texts.dart';
import 'l10n/messages_localizations.dart';
import 'person_parts.dart';
import 'private_chat_page.dart';

/// What the link or the QR code of a person opens: which account it is,
/// whether the phone can be sure who that is, and the way to a private chat
/// with them.
///
/// Every page that gets a [LinkTarget_User] from `UsirApp.openLink` opens
/// this one, however the link came in: here it is compared with what the
/// servers show.
class PersonPage extends StatelessWidget {
  const PersonPage({super.key, required this.link, required this.target});

  /// The link, or the content of the QR code.
  final String link;

  /// What the core library made of it.
  final LinkTarget_User target;

  String get _userId => target.userId;

  void _compose(BuildContext context, ChatSummary? chat) => openPage<void>(
    context,
    ComposeRequestPage(
      target: ChatTarget.user(userId: _userId),
      userId: _userId,
      name: chat?.peerName,
      overTabs: true,
    ),
  );

  Future<void> _composeAnyway(BuildContext context, ChatSummary? chat) async {
    final texts = MessagesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.messagesPersonAnywayTitle,
      text: texts.messagesPersonAnywayText,
      confirmLabel: texts.messagesPersonAnyway,
      danger: true,
    );
    if (sure && context.mounted) _compose(context, chat);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreList<ChatSummary, ChatListDiff>(
      stream: (core) => core.chats().chatList(),
      apply: applyChatChange,
      builder: (context, chats) => _page(context, session, chats),
    ),
  );

  /// The page; [session] and [chats] are `null` until they are known.
  Widget _page(
    BuildContext context,
    SessionState? session,
    List<ChatSummary>? chats,
  ) {
    final texts = MessagesLocalizations.of(context);
    final chat = chats?.where((chat) => chat.peerUserId == _userId).firstOrNull;
    return UsirPage(
      title: texts.messagesPerson,
      children: [
        PersonHead(target: target, name: chat?.peerName),
        if (session == null)
          // Nobody is asked about what may be the user's own account.
          const SizedBox.shrink()
        else if (session.userId == _userId)
          NoticeCard(
            key: const Key('person.own'),
            text: texts.messagesStartSelf,
          )
        else
          LinkedIdentity(
            link: link,
            target: target,
            name: chat?.peerName,
            below: (context, identity) =>
                chats == null ? null : _button(context, identity, chat),
          ),
      ],
    );
  }

  /// The way to the chat; none while nothing would go to this identity.
  Widget? _button(
    BuildContext context,
    ContactIdentity identity,
    ChatSummary? chat,
  ) {
    final texts = MessagesLocalizations.of(context);
    final open = switch (chat?.state) {
      ChatState.active || ChatState.requested || ChatState.incoming => true,
      ChatState.declined || ChatState.peerLeft || null => false,
    };
    if (open) {
      return UsirButton(
        key: const Key('person.open'),
        label: texts.messagesPersonOpen,
        onPressed: () => openOverFirstPage<void>(
          context,
          PrivateChatPage(chatId: chat!.chatId),
        ),
      );
    }
    if (!identity.reachable) return null;
    return identity.linkMismatch
        ? UsirButton(
            key: const Key('person.anyway'),
            label: texts.messagesPersonAnyway,
            rank: ButtonRank.secondary,
            onPressed: () => _composeAnyway(context, chat),
          )
        : UsirButton(
            key: const Key('person.chat'),
            label: texts.messagesPersonChat,
            onPressed: () => _compose(context, chat),
          );
  }
}
