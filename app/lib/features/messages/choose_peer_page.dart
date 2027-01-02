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
import '../conversation/opened_conversation.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'verify_in_person_page.dart';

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

  /// The account of whoever the user verified in person from here.
  String? _verified;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_conversation == null) _onOpen();
  }

  @override
  void dispose() {
    _states?.cancel();
    _conversation?.letGo();
    _open.dispose();
    _choose.dispose();
    super.dispose();
  }

  Future<void> _onOpen() {
    final chats = CoreScope.of(context).chats();
    return _open.run(() async {
      final conversation = await chats.openConversation(chatId: widget.chatId);
      if (!mounted) return conversation.letGo();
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
    closePageOf<void>(context);
  }

  /// Finds out whose account is on the phone in front of the user, which can
  /// be any of these, or none.
  void _onVerify() => openPage<void>(
    context,
    VerifyInPersonPage(
      contact: null,
      onVerified: (account) => setState(() => _verified = account),
    ),
    modal: true,
  );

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
        (final state?, _) => _accounts(context, state.otherAccounts),
      },
    );
  }

  Widget _accounts(BuildContext context, List<RoomAccount> accounts) {
    final texts = MessagesLocalizations.of(context);
    final verified = _verified;
    return UsirPage(
      title: texts.messagesChoose,
      children: [
        Text(
          texts.messagesChooseText,
          style: Theme.of(context).textTheme.bodyLarge,
        ),
        UsirButton(
          key: const Key('choose.verify'),
          label: texts.messagesVerify,
          icon: Icons.qr_code_scanner,
          rank: ButtonRank.secondary,
          onPressed: _choose.running ? null : _onVerify,
        ),
        if (verified != null && !accounts.any((a) => a.userId == verified))
          NoticeCard(
            key: const Key('choose.notHere'),
            tone: Tone.warning,
            title: texts.messagesChooseVerified,
            text: texts.messagesChooseVerifiedText(verified),
          ),
        if (_choose.error case final error?)
          ErrorNotice(error: error, text: _describe(context, error)),
        Section(
          children: [
            for (final account in accounts)
              SectionRow(
                key: Key('choose.${account.userId}'),
                leading: Avatar(id: account.userId, name: account.name),
                title: accountName(account) ?? texts.messagesNameless,
                subtitle: account.userId,
                trailing: account.userId == verified
                    ? Icon(
                        Icons.verified_user_outlined,
                        color: Tone.success.ink(UsirColors.of(context)),
                        semanticLabel: texts.messagesContactVerified,
                      )
                    : null,
                onTap: _choose.running ? null : () => _onChoose(account),
              ),
          ],
        ),
      ],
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
