// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'managed_communities.dart';

// What the user can do with a private chat on more than one page. Each
// function asks first where something is lost, runs on an action of the
// page, which shows its error, and says at the bottom of the screen when it
// went through. It gives whether it did.

/// Blocks the peer of [chat]. The question ends with [also]: what comes with
/// it on that page.
Future<bool> blockPeer(
  BuildContext context,
  UserAction action,
  ChatSummary chat, {
  String? also,
}) => _block(
  context,
  action,
  chatName(context, chat),
  (chats) => chats.blockPeer(chatId: chat.chatId),
  userId: chat.peerUserId,
  also: also,
);

/// Blocks somebody that there may be no chat with, such as a member of a
/// community, who has the [name] there, and the account [userId] if this phone
/// may know it. The question ends with [also], as in [blockPeer].
Future<bool> blockAccount(
  BuildContext context,
  UserAction action,
  ChatTarget target, {
  required String name,
  String? userId,
  String? also,
}) => _block(
  context,
  action,
  name,
  (chats) => chats.blockAccount(target: target),
  userId: userId,
  also: also,
);

Future<bool> _block(
  BuildContext context,
  UserAction action,
  String name,
  Future<void> Function(ChatsApi chats) block, {
  required String? userId,
  String? also,
}) async {
  final texts = MessagesLocalizations.of(context);
  String? managed;
  // On the action, so that a second tap meanwhile does not ask twice.
  final isKnown = await action.run(() async {
    managed = await managedCommunitiesText(context, userId);
  });
  if (!isKnown || !context.mounted) return false;
  final sure = await confirm(
    context,
    title: texts.messagesBlockTitle(name),
    text: [texts.messagesBlockText, ?managed, ?also].join('\n\n'),
    confirmLabel: texts.messagesBlockConfirm,
    danger: true,
  );
  if (!sure || !context.mounted) return false;
  final chats = CoreScope.of(context).chats();
  final blocked = await action.run(() => block(chats));
  if (blocked && context.mounted) toast(context, texts.messagesBlockedToast);
  return blocked;
}

/// Unblocks the peer of [chat].
Future<bool> unblockPeer(
  BuildContext context,
  UserAction action,
  ChatSummary chat,
) async {
  final texts = MessagesLocalizations.of(context);
  final chats = CoreScope.of(context).chats();
  final unblocked = await action.run(
    () => chats.unblockPeer(chatId: chat.chatId),
  );
  if (unblocked && context.mounted) {
    toast(context, texts.messagesUnblockedToast);
  }
  return unblocked;
}

/// Deletes [chat], which withdraws a request that has no answer yet. The
/// question says what goes, what the peer sees and what stays on the phone.
Future<bool> deleteChat(
  BuildContext context,
  UserAction action,
  ChatSummary chat,
) async {
  final texts = MessagesLocalizations.of(context);
  final withdraw = chat.state == ChatState.requested;
  final what = switch (chat.state) {
    ChatState.requested => texts.messagesWithdrawText,
    ChatState.active => texts.messagesDeleteText,
    ChatState.incoming ||
    ChatState.declined ||
    ChatState.peerLeft => texts.messagesDeleteLeftText,
  };
  final sure = await confirm(
    context,
    title: withdraw ? texts.messagesWithdraw : texts.messagesDelete,
    text: '$what\n\n${texts.messagesDeleteKept}',
    confirmLabel: withdraw
        ? texts.messagesWithdrawConfirm
        : texts.messagesDeleteConfirm,
    danger: true,
  );
  if (!sure || !context.mounted) return false;
  final chats = CoreScope.of(context).chats();
  final deleted = await action.run(() => chats.deleteChat(chatId: chat.chatId));
  if (deleted && context.mounted) {
    toast(
      context,
      withdraw ? texts.messagesWithdrawnToast : texts.messagesDeletedToast,
    );
  }
  return deleted;
}
