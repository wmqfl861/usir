// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'chat_texts.dart';
import 'compose_request_page.dart';
import 'contact_texts.dart';
import 'identity_panel.dart';
import 'l10n/messages_localizations.dart';
import 'private_chat_page.dart';

/// What the link or the QR code of a person opens: which account it is,
/// whether the phone can be sure who that is, and the way to a private chat
/// with them.
///
/// Every page that gets a [LinkTarget_User] from `UsirApp.openLink` opens
/// this one, however the link came in: here it is compared with what the
/// servers show.
class PersonPage extends StatefulWidget {
  const PersonPage({super.key, required this.link, required this.target});

  /// The link, or the content of the QR code.
  final String link;

  /// What the core library made of it.
  final LinkTarget_User target;

  @override
  State<PersonPage> createState() => _PersonPageState();
}

class _PersonPageState extends State<PersonPage> {
  /// Whether the user agreed that the app asks the server of the account,
  /// where that needs their word.
  late bool _agreed = !widget.target.askFirst;

  String get _userId => widget.target.userId;

  void _compose(ChatSummary? chat) => openPage<void>(
    context,
    ComposeRequestPage(
      target: ChatTarget.user(userId: _userId),
      userId: _userId,
      name: chat?.peerName,
      overTabs: true,
    ),
  );

  Future<void> _composeAnyway(ChatSummary? chat) async {
    final texts = MessagesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.messagesPersonAnywayTitle,
      text: texts.messagesPersonAnywayText,
      confirmLabel: texts.messagesPersonAnyway,
      danger: true,
    );
    if (sure && mounted) _compose(chat);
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
    final server = widget.target.serverName;
    return UsirPage(
      title: texts.messagesPerson,
      children: [
        ProfileHeader(
          avatar: Avatar(
            id: _userId,
            name: chat?.peerName,
            size: ProfileHeader.avatarSize,
          ),
          name: chat == null ? null : chatName(context, chat),
        ),
        Section(
          children: [
            CopyRow(title: texts.messagesAccountId, value: _userId),
            SectionRow(title: texts.messagesPersonServer, value: server),
          ],
        ),
        if (session == null)
          // Nobody is asked about what may be the user's own account.
          const SizedBox.shrink()
        else if (session.userId == _userId)
          NoticeCard(
            key: const Key('person.own'),
            text: texts.messagesStartSelf,
          )
        else if (_agreed)
          IdentityPanel(
            contact: ContactRef.user(userId: _userId),
            name: chat?.peerName,
            link: widget.link,
            below: (context, identity) =>
                chats == null ? null : _button(context, identity, chat),
          )
        else ...[
          NoticeCard(
            title: texts.messagesPersonAsk,
            text: texts.messagesPersonAskText(server),
          ),
          UsirButton(
            key: const Key('person.goOn'),
            label: texts.messagesPersonGoOn,
            onPressed: () => setState(() => _agreed = true),
          ),
        ],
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
            onPressed: () => _composeAnyway(chat),
          )
        : UsirButton(
            key: const Key('person.chat'),
            label: texts.messagesPersonChat,
            onPressed: () => _compose(chat),
          );
  }
}
