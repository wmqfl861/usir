// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';

/// Asks which of the accounts in a private chat is the peer: the chat came
/// back from the server, without what the phone had on record about it
/// ([ChatAlert.peerChoiceNeeded]).
class ChoosePeerPage extends StatefulWidget {
  const ChoosePeerPage({super.key, required this.chatId});

  /// The chat.
  final String chatId;

  @override
  State<ChoosePeerPage> createState() => _ChoosePeerPageState();
}

class _ChoosePeerPageState extends State<ChoosePeerPage> {
  final _open = UserAction();
  final _choose = UserAction();
  Conversation? _conversation;
  StreamSubscription<ConversationState>? _states;
  ConversationState? _state;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_conversation == null) _onOpen();
  }

  @override
  void dispose() {
    _states?.cancel();
    _conversation?.dispose();
    _open.dispose();
    _choose.dispose();
    super.dispose();
  }

  Future<void> _onOpen() {
    final chats = CoreScope.of(context).chats();
    return _open.run(() async {
      final conversation = await chats.openConversation(chatId: widget.chatId);
      if (!mounted) return conversation.dispose();
      _conversation = conversation;
      _states = conversation.state().listen(
        (state) => setState(() => _state = state),
      );
    });
  }

  Future<void> _onChoose(RoomAccount account) async {
    final texts = MessagesLocalizations.of(context);
    final name = accountName(account);
    final sure = await confirm(
      context,
      title: texts.messagesChooseTitle,
      text: texts.messagesChooseConfirmText([?name, account.userId].join('\n')),
      confirmLabel: texts.messagesChooseConfirm,
    );
    if (!sure || !mounted) return;
    final chosen = await _choose.run(
      () => _conversation!.choosePeer(userId: account.userId),
    );
    if (!chosen || !mounted) return;
    toast(context, texts.messagesChosen);
    closePage(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_open, _choose]),
      builder: (context, _) => switch ((_state, _open.error)) {
        (null, final error?) => UsirPage.custom(
          title: texts.messagesChoose,
          body: PageError(
            error: error,
            text: chatErrorText(context, error),
            onRetry: _onOpen,
          ),
        ),
        (null, _) => UsirPage.custom(
          title: texts.messagesChoose,
          body: const PageLoading(),
        ),
        (final state?, _) when state.noSend != _needed && !_choose.running =>
          UsirPage.custom(
            title: texts.messagesChoose,
            body: PagePlaceholder(
              icon: Icons.how_to_reg_outlined,
              title: texts.messagesChooseSettled,
            ),
          ),
        (final state?, _) => UsirPage(
          title: texts.messagesChoose,
          children: [
            Text(
              texts.messagesChooseText,
              style: Theme.of(context).textTheme.bodyLarge,
            ),
            ActionError(action: _choose, describe: _describe),
            Section(
              children: [
                for (final account in state.otherAccounts)
                  SectionRow(
                    key: Key('choose.${account.userId}'),
                    leading: Avatar(id: account.userId, name: account.name),
                    title: accountName(account) ?? texts.messagesNameless,
                    subtitle: account.userId,
                    onTap: _choose.running ? null : () => _onChoose(account),
                  ),
              ],
            ),
          ],
        ),
      },
    );
  }

  /// Why there is something to choose.
  static const _needed = NoSendReason.chatAlert(
    alert: ChatAlert.peerChoiceNeeded,
  );

  static String _describe(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.notFound
      ? MessagesLocalizations.of(context).messagesChooseGone
      : chatErrorText(context, error);
}
