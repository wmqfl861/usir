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
import '../reports/operator_report_page.dart';
import '../reports/operator_subject.dart';
import 'alert_card.dart';
import 'chat_actions.dart';
import 'chat_info_page.dart';
import 'chat_texts.dart';
import 'compose_request_page.dart';
import 'forward_page.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';
import 'request_page.dart';

/// A private chat: its messages, with what is wrong about its safety above
/// them, and below them the field for writing, or why nothing can be sent.
class PrivateChatPage extends StatefulWidget {
  const PrivateChatPage({super.key, required this.chatId});

  /// The chat.
  final String chatId;

  @override
  State<PrivateChatPage> createState() => _PrivateChatPageState();
}

class _PrivateChatPageState extends State<PrivateChatPage> {
  /// What the user does in place of writing. It belongs to the page: the panel
  /// that asks for it may go before the answer is there.
  final _action = UserAction();

  /// The chat as the user deleted it: it leaves the list a moment before the
  /// page closes.
  ChatSummary? _deleted;

  /// Whether the chat was a request to the user when it was last there. The
  /// page for that one goes on when the user declines it.
  bool _isRequest = false;

  @override
  void dispose() {
    _action.dispose();
    super.dispose();
  }

  Future<void> _onDelete(ChatSummary chat) async {
    setState(() => _deleted = chat);
    final deleted = await deleteChat(context, _action, chat);
    if (!mounted) return;
    if (deleted) {
      closePageOf<void>(context);
    } else {
      setState(() => _deleted = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ChatValue(
      chatId: widget.chatId,
      builder: (context, listed, {required loaded}) {
        final chat = _deleted ?? listed;
        // Until it is answered, a request has a page of its own.
        if (chat != null) _isRequest = chat.state == ChatState.incoming;
        if (_isRequest) return RequestPage(chatId: widget.chatId);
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
        return UsirPage.custom(
          title: chatName(context, chat),
          actions: [
            IconButton(
              key: const Key('chat.info'),
              tooltip: texts.messagesInfo,
              icon: const Icon(Icons.more_horiz),
              onPressed: () =>
                  openPage<void>(context, ChatInfoPage(chatId: widget.chatId)),
            ),
          ],
          body: switch (chat.state) {
            ChatState.active || ChatState.peerLeft => _messages(chat),
            // There are none before the peer accepts.
            _ => _OwnRequest(chat: chat, panel: _panel(chat)),
          },
        );
      },
    );
  }

  Widget _panel(ChatSummary chat) => _Panel(
    chat: chat,
    action: _action,
    onDelete: () => _onDelete(chat),
    onUnblock: () => unblockPeer(context, _action, chat),
  );

  Widget _messages(ChatSummary chat) => ConversationView(
    key: ValueKey(widget.chatId),
    id: widget.chatId,
    open: (core) => core.chats().openConversation(chatId: widget.chatId),
    nudge: (core) => core.chats().nudge(chatId: widget.chatId),
    onForward: forwardMessage,
    onReport: (context, message) => openPage<void>(
      context,
      OperatorReportPage(
        subject: ReportedChat(chat),
        messages: [(channel: null, messageId: message.messageId)],
      ),
    ),
    describe: chatErrorText,
    notices: (context, state) => _notices(context, chat, state.otherAccounts),
    panel: (context, reason) => switch (reason) {
      NoSendReason_ChatAlert(:final alert) => _AlertPanel(
        chat: chat,
        alert: alert,
      ),
      NoSendReason_PeerBlocked() when chat.blocked => _panel(chat),
      NoSendReason_ChatNotActive() when chat.state == ChatState.peerLeft =>
        _panel(chat),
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
  const _OwnRequest({required this.chat, required this.panel});

  final ChatSummary chat;

  /// What stands in place of the field for writing.
  final Widget panel;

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
                      child: ChatAlertCard(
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
                  : panel,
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
          child: ChatAlertCard(chat: chat, alert: alert),
        ),
      ),
    ),
  );
}

/// Why nothing can be sent in the chat as it is, and what the user can do.
class _Panel extends StatelessWidget {
  const _Panel({
    required this.chat,
    required this.action,
    required this.onDelete,
    required this.onUnblock,
  });

  final ChatSummary chat;

  /// Runs while the user does one of the two.
  final UserAction action;
  final VoidCallback onDelete;
  final VoidCallback onUnblock;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final (text, button) = switch (chat) {
      ChatSummary(blocked: true) => (
        texts.messagesBlockedPanel,
        _button(
          key: 'chat.unblock',
          label: texts.messagesUnblock,
          onPressed: onUnblock,
        ),
      ),
      ChatSummary(state: ChatState.requested) => (
        texts.messagesRequestedPanel,
        _button(
          key: 'chat.withdraw',
          label: texts.messagesWithdraw,
          onPressed: onDelete,
        ),
      ),
      // Another request would not get through either.
      ChatSummary(ended: ChatEnd.serverBlocked, :final state) => (
        state == ChatState.declined
            ? texts.messagesRequestVoidPanel
            : texts.messagesServerBlockedPanel,
        null,
      ),
      ChatSummary(state: ChatState.declined, :final peerUserId) => (
        texts.messagesDeclinedPanel,
        _askAgainButton(context, peerUserId),
      ),
      ChatSummary(:final peerUserId) => (
        texts.messagesPeerLeftPanel,
        _askAgainButton(context, peerUserId),
      ),
    };
    return ClosedPanel(
      text: text,
      children: [
        ActionError(action: action, describe: chatErrorText),
        ?button,
      ],
    );
  }

  Widget _button({
    required String key,
    required String label,
    required VoidCallback onPressed,
  }) => ListenableBuilder(
    listenable: action,
    builder: (context, _) => UsirButton(
      key: Key(key),
      label: label,
      rank: ButtonRank.secondary,
      busy: action.running,
      onPressed: onPressed,
    ),
  );

  /// Only with the account: for a member of a community who does not show it
  /// a new request starts in the member list.
  Widget? _askAgainButton(BuildContext context, String? userId) =>
      userId == null
      ? null
      : _button(
          key: 'chat.askAgain',
          label: MessagesLocalizations.of(context).messagesRequestAgain,
          onPressed: () => openPage<void>(
            context,
            ComposeRequestPage(
              target: ChatTarget.user(userId: userId),
              userId: userId,
              name: chat.peerName,
              overTabs: true,
            ),
          ),
        );
}
