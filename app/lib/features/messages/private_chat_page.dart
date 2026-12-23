// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../conversation/conversation_view.dart';
import 'chat_actions.dart';
import 'chat_info_page.dart';
import 'chat_texts.dart';
import 'compose_request_page.dart';
import 'contact_page.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';
import 'request_page.dart';

/// A private chat: its messages, with what is wrong about its safety above
/// them, and below them the field for writing, or why nothing can be sent.
class PrivateChatPage extends StatelessWidget {
  const PrivateChatPage({super.key, required this.chatId});

  /// The chat.
  final String chatId;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ChatValue(
      chatId: chatId,
      builder: (context, chat, {required loaded}) {
        if (chat == null) {
          return UsirPage.custom(
            title: loaded ? texts.messagesTitle : '',
            body: loaded
                ? PagePlaceholder(
                    icon: Icons.chat_bubble_outline,
                    title: texts.messagesGone,
                  )
                : const PageLoading(),
          );
        }
        // Until it is answered, a request has a page of its own.
        if (chat.state == ChatState.incoming) {
          return RequestPage(chatId: chatId);
        }
        return UsirPage.custom(
          title: chatName(context, chat),
          actions: [
            IconButton(
              key: const Key('chat.info'),
              tooltip: texts.messagesInfo,
              icon: const Icon(Icons.more_horiz),
              onPressed: () =>
                  openPage<void>(context, ChatInfoPage(chatId: chatId)),
            ),
          ],
          body: switch (chat.state) {
            ChatState.active || ChatState.peerLeft => _messages(chat),
            // There are none before the peer accepts.
            _ => _OwnRequest(chat: chat),
          },
        );
      },
    );
  }

  Widget _messages(ChatSummary chat) => ConversationView(
    key: ValueKey(chatId),
    id: chatId,
    open: (core) => core.chats().openConversation(chatId: chatId),
    describe: chatErrorText,
    notices: (context, state) => _notices(context, chat, state.otherAccounts),
    panel: (context, reason) => switch (reason) {
      NoSendReason_ChatAlert(:final alert) => _AlertPanel(
        chat: chat,
        alert: alert,
      ),
      NoSendReason_PeerBlocked() when chat.blocked => _Panel(chat: chat),
      NoSendReason_ChatNotActive() when chat.state == ChatState.peerLeft =>
        _Panel(chat: chat),
      _ => null,
    },
  );

  /// The alerts that stop nothing. One that does takes the place of the field
  /// for writing.
  Widget? _notices(
    BuildContext context,
    ChatSummary chat,
    List<RoomAccount> others,
  ) {
    final texts = MessagesLocalizations.of(context);
    final banners = [
      for (final alert in chat.alerts)
        if (!alert.stopsSending)
          for (final (index, text) in [
            if (alert == ChatAlert.extraAccount && others.isNotEmpty)
              for (final account in others)
                texts.messagesExtraAccountNamed(account.userId)
            else
              alert.title(context),
          ].indexed)
            StatusBanner(
              key: Key('alert.${alert.name}${index == 0 ? '' : '.$index'}'),
              tone: alert.tone,
              text: text,
              onTap: () => tell(
                context,
                title: alert.title(context),
                text: alert.explanation(context),
              ),
            ),
    ];
    return banners.isEmpty ? null : Column(children: banners);
  }
}

/// A request of the user that the peer has not accepted.
class _OwnRequest extends StatelessWidget {
  const _OwnRequest({required this.chat});

  final ChatSummary chat;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => LayoutBuilder(
      builder: (context, constraints) => Column(
        children: [
          Expanded(
            child: ContentWidth(
              child: ListView(
                padding: const EdgeInsets.all(Gaps.l),
                children: [
                  for (final alert in chat.alerts)
                    Padding(
                      padding: const EdgeInsets.only(bottom: Gaps.m),
                      child: _AlertCard(
                        chat: chat,
                        alert: alert,
                        readOnly: readOnly,
                      ),
                    ),
                  if (chat.request?.note?.trim() case final note?
                      when note.isNotEmpty)
                    _OwnNote(note: note),
                ],
              ),
            ),
          ),
          ConstrainedBox(
            // The note keeps some room above very large text.
            constraints: BoxConstraints(maxHeight: constraints.maxHeight * 0.6),
            child: SingleChildScrollView(
              primary: false,
              child: readOnly
                  ? ClosedPanel(
                      text: MessagesLocalizations.of(context).messagesReadOnly,
                    )
                  : _Panel(chat: chat),
            ),
          ),
        ],
      ),
    ),
  );
}

/// The note that the user sent with the request. Once the peer accepts, it is
/// the first message.
class _OwnNote extends StatelessWidget {
  const _OwnNote({required this.note});

  final String note;

  @override
  Widget build(BuildContext context) => Align(
    alignment: AlignmentDirectional.centerEnd,
    child: Container(
      margin: const EdgeInsetsDirectional.only(start: Gaps.xxl * 2),
      padding: const EdgeInsets.symmetric(horizontal: Gaps.m, vertical: Gaps.s),
      decoration: BoxDecoration(
        color: UsirColors.of(context).ownBubble,
        borderRadius: BorderRadius.circular(Corners.medium),
      ),
      child: Text(note, style: Theme.of(context).textTheme.bodyLarge),
    ),
  );
}

/// What is wrong with the safety of the chat, and the way to what the user
/// can do about it.
class _AlertCard extends StatelessWidget {
  const _AlertCard({
    required this.chat,
    required this.alert,
    this.readOnly = false,
  });

  final ChatSummary chat;
  final ChatAlert alert;

  /// Whether the account can only be read: then there is nothing to do.
  final bool readOnly;

  @override
  Widget build(BuildContext context) => NoticeCard(
    key: Key('alert.${alert.name}'),
    tone: alert.tone,
    title: alert.title(context),
    text: alert.explanation(context),
    actions: [
      if (alert.wayOut(context) case final label? when !readOnly)
        UsirButton(
          key: Key('alert.${alert.name}.open'),
          label: label,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: () => openIdentity(context, chat),
        ),
    ],
  );
}

/// The alert that nothing can be sent for, in place of the field for writing.
class _AlertPanel extends StatelessWidget {
  const _AlertPanel({required this.chat, required this.alert});

  final ChatSummary chat;
  final ChatAlert alert;

  @override
  Widget build(BuildContext context) => Material(
    color: UsirColors.of(context).surface,
    child: SafeArea(
      top: false,
      child: ContentWidth(
        child: Padding(
          padding: const EdgeInsets.all(Gaps.m),
          child: _AlertCard(chat: chat, alert: alert),
        ),
      ),
    ),
  );
}

/// Why nothing can be sent in the chat as it is, and what the user can do.
class _Panel extends StatefulWidget {
  const _Panel({required this.chat});

  final ChatSummary chat;

  @override
  State<_Panel> createState() => _PanelState();
}

class _PanelState extends State<_Panel> {
  final _action = UserAction();

  @override
  void dispose() {
    _action.dispose();
    super.dispose();
  }

  Future<void> _delete() async {
    final deleted = await deleteChat(context, _action, widget.chat);
    if (deleted && mounted) closePage(context);
  }

  void _askAgain(String userId) => openPage<void>(
    context,
    ComposeRequestPage(
      target: ChatTarget.user(userId: userId),
      userId: userId,
      name: widget.chat.peerName,
      overTabs: true,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final chat = widget.chat;
    final (text, button) = switch (chat) {
      ChatSummary(blocked: true) => (
        texts.messagesBlockedPanel,
        _button(
          key: 'chat.unblock',
          label: texts.messagesUnblock,
          onPressed: () => unblockPeer(context, _action, chat),
        ),
      ),
      ChatSummary(state: ChatState.requested) => (
        texts.messagesRequestedPanel,
        _button(
          key: 'chat.withdraw',
          label: texts.messagesWithdraw,
          onPressed: _delete,
        ),
      ),
      ChatSummary(state: ChatState.declined, :final peerUserId) => (
        texts.messagesDeclinedPanel,
        _askAgainButton(peerUserId),
      ),
      ChatSummary(:final peerUserId) => (
        texts.messagesPeerLeftPanel,
        _askAgainButton(peerUserId),
      ),
    };
    return ClosedPanel(
      text: text,
      children: [
        ActionError(action: _action, describe: chatErrorText),
        ?button,
      ],
    );
  }

  Widget _button({
    required String key,
    required String label,
    required VoidCallback onPressed,
  }) => ListenableBuilder(
    listenable: _action,
    builder: (context, _) => UsirButton(
      key: Key(key),
      label: label,
      rank: ButtonRank.secondary,
      busy: _action.running,
      onPressed: onPressed,
    ),
  );

  /// Only with the account: for a member of a community who does not show it
  /// a new request starts in the member list.
  Widget? _askAgainButton(String? userId) => userId == null
      ? null
      : _button(
          key: 'chat.askAgain',
          label: MessagesLocalizations.of(context).messagesRequestAgain,
          onPressed: () => _askAgain(userId),
        );
}
