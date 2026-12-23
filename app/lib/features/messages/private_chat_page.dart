// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'chat_actions.dart';
import 'chat_info_page.dart';
import 'chat_texts.dart';
import 'compose_request_page.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';
import 'request_page.dart';

/// A private chat: what is wrong with its safety at the top, the messages,
/// and at the bottom why nothing can be sent, when that is so.
///
/// The messages and the field for writing come with `Conversation`
/// (`core/usir-ffi/src/api/conversation.rs`).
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
        return _Chat(chat: chat);
      },
    );
  }
}

class _Chat extends StatelessWidget {
  const _Chat({required this.chat});

  final ChatSummary chat;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return UsirPage.custom(
      title: chatName(context, chat),
      actions: [
        IconButton(
          key: const Key('chat.info'),
          tooltip: texts.messagesInfo,
          icon: const Icon(Icons.more_horiz),
          onPressed: () =>
              openPage<void>(context, ChatInfoPage(chatId: chat.chatId)),
        ),
      ],
      body: Column(
        children: [
          Expanded(
            child: ContentWidth(
              child: ListView(
                padding: const EdgeInsets.all(Gaps.l),
                children: [
                  for (final alert in chat.alerts)
                    Padding(
                      padding: const EdgeInsets.only(bottom: Gaps.m),
                      child: NoticeCard(
                        key: Key('alert.${alert.name}'),
                        tone: alert.tone,
                        title: alert.title(context),
                        text: alert.explanation(context),
                      ),
                    ),
                  if (chat.request?.note?.trim() case final note?
                      when note.isNotEmpty)
                    _OwnNote(note: note),
                ],
              ),
            ),
          ),
          ReadOnlyValue(
            builder: (context, readOnly) =>
                _BottomPanel(chat: chat, readOnly: readOnly),
          ),
        ],
      ),
    );
  }
}

/// The note that the user sent with the request, as the first message.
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

/// Why nothing can be sent in the chat now, and what the user can do.
class _BottomPanel extends StatefulWidget {
  const _BottomPanel({required this.chat, required this.readOnly});

  final ChatSummary chat;
  final bool readOnly;

  @override
  State<_BottomPanel> createState() => _BottomPanelState();
}

class _BottomPanelState extends State<_BottomPanel> {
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
      _ when widget.readOnly => (texts.messagesReadOnly, null),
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
      ChatSummary(state: ChatState.peerLeft, :final peerUserId) => (
        texts.messagesPeerLeftPanel,
        _askAgainButton(peerUserId),
      ),
      // The field for writing goes here.
      _ => (null, null),
    };
    if (text == null) return const SizedBox.shrink();
    final colors = UsirColors.of(context);
    return Material(
      color: colors.surface,
      child: SafeArea(
        top: false,
        child: ContentWidth(
          child: Padding(
            padding: const EdgeInsets.all(Gaps.l),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: Gaps.m,
              children: [
                Text(
                  text,
                  key: const Key('chat.panel'),
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.bodyMedium!
                      .copyWith(color: colors.muted),
                ),
                ActionError(action: _action, describe: chatErrorText),
                ?button,
              ],
            ),
          ),
        ),
      ),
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
