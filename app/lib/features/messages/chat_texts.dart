// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
import '../conversation/message_texts.dart';
import 'l10n/messages_localizations.dart';

/// The core library's error codes of private chats
/// (`core/usir-ffi/src/api/chats.rs`).
abstract final class ChatErrorCodes {
  /// A note needs the user's confirmation that it goes through the servers.
  static const noteUnconfirmed = 'USIR_CHAT_NOTE_UNCONFIRMED';

  /// "Hide IP" without a relay of the account's server.
  static const noRelay = 'USIR_CHAT_NO_RELAY';

  /// The chat is not in the state that the call needs.
  static const wrongState = 'USIR_CHAT_WRONG_STATE';

  /// The user blocked the peer.
  static const peerBlocked = 'USIR_CHAT_PEER_BLOCKED';

  /// No such account, or one that has not set up encryption yet.
  static const peerUnavailable = 'USIR_CHAT_PEER_UNAVAILABLE';

  /// The user has to confirm the peer first: its identity changed, or the chat
  /// came back from the server without the phone's own records.
  static const identityUnconfirmed = 'USIR_CHAT_IDENTITY_UNCONFIRMED';

  /// The peer is changing its identity key.
  static const identityUpdating = 'USIR_CHAT_IDENTITY_UPDATING';

  /// The peer's identity fails its check.
  static const identityRefused = 'USIR_CHAT_IDENTITY_REFUSED';
}

/// What to tell the user about an [error] of a private chat.
String chatErrorText(BuildContext context, UsirError error) {
  final texts = MessagesLocalizations.of(context);
  String wait(Duration otherwise) =>
      waitText(context, retryAfter(error) ?? otherwise);
  return switch (error.code) {
    ChatErrorCodes.noRelay => texts.messagesNoRelay,
    ChatErrorCodes.wrongState => texts.messagesErrorState,
    ChatErrorCodes.peerBlocked => texts.messagesErrorBlocked,
    ChatErrorCodes.peerUnavailable => texts.messagesErrorUnavailable,
    ChatErrorCodes.identityUnconfirmed => texts.messagesErrorUnconfirmed,
    ChatErrorCodes.identityUpdating => texts.messagesErrorIdentityUpdating(
      wait(const Duration(minutes: 1)),
    ),
    ChatErrorCodes.identityRefused => texts.messagesErrorIdentityRefused,
    UsirErrorCodes.dmRequestLimitExceeded => texts.messagesErrorRequestLimit(
      wait(const Duration(days: 1)),
    ),
    UsirErrorCodes.dmNudgeLimitExceeded => texts.messagesErrorNudgeLimit(
      wait(const Duration(hours: 1)),
    ),
    UsirErrorCodes.dmThirdAccount => texts.messagesErrorThirdAccount,
    UsirErrorCodes.governanceServerBlocked => texts.messagesErrorServerBlocked,
    _ when error.kind == ErrorKind.notFound => texts.messagesErrorGone,
    _ => fileErrorText(context, error),
  };
}

/// Whom a private chat is with.
extension ChatPeer on ChatSummary {
  /// Whether the user has not said yet which account the peer is. Until then
  /// there is nobody to block or to report.
  bool get isUnchosen => alerts.contains(ChatAlert.peerChoiceNeeded);
}

/// What the app calls the peer of [chat]: its name, or its account where it
/// has none.
String chatName(BuildContext context, ChatSummary chat) {
  final texts = MessagesLocalizations.of(context);
  if (chat.isUnchosen) return texts.messagesUnchosen;
  return nameLine(chat.peerName) ?? chat.peerUserId ?? texts.messagesNameless;
}

/// The account of the peer of [chat], for below what [chatName] gives: names
/// can be alike. `null` where that is the account already.
String? accountBelowName(ChatSummary chat) =>
    nameLine(chat.peerName) == null ? null : chat.peerUserId;

/// What the app calls [blocked].
String blockedName(BuildContext context, BlockedAccount blocked) =>
    nameLine(blocked.name) ??
    blocked.userId ??
    MessagesLocalizations.of(context).messagesNameless;

/// The name of [account], if it has one. Accounts choose their names
/// themselves, so the app shows the account ID as well.
String? accountName(RoomAccount account) => nameLine(account.name);

/// The picture of the peer of [chat], which keeps its colour in every list.
class ChatAvatar extends StatelessWidget {
  const ChatAvatar({super.key, required this.chat, this.size = 48});

  /// The chat.
  final ChatSummary chat;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    id: chat.peerUserId ?? chat.chatId,
    name: chat.peerName,
    size: size,
  );
}

/// The latest message of a chat, on one line.
String previewText(BuildContext context, ChatPreview preview) {
  final outgoing = preview.outgoing;
  if (preview.kind == PreviewKind.recalled) {
    return recalledText(
      context,
      RecalledBy.sender,
      outgoing: outgoing,
      name: null,
    );
  }
  final what = messageOnOneLine(context, preview.kind, preview.text);
  return outgoing ? MessagesLocalizations.of(context).messagesOwn(what) : what;
}

/// What the app says about something that is wrong with the safety of a
/// private chat.
extension ChatAlertTexts on ChatAlert {
  /// The point of it, in the list and as the title on the page of the chat.
  String title(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (this) {
      ChatAlert.extraAccount => texts.messagesExtraAccount,
      ChatAlert.identityChanged => texts.messagesIdentityChanged,
      ChatAlert.identityUpdating => texts.messagesIdentityUpdating,
      ChatAlert.identityRefused => texts.messagesIdentityRefused,
      ChatAlert.peerChoiceNeeded => texts.messagesPeerChoice,
      ChatAlert.peerUnconfirmed => texts.messagesPeerUnconfirmed,
    };
  }

  /// What it means and what the user can do.
  String explanation(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (this) {
      ChatAlert.extraAccount => texts.messagesExtraAccountText,
      ChatAlert.identityChanged => texts.messagesIdentityChangedText,
      ChatAlert.identityUpdating => texts.messagesIdentityUpdatingText,
      ChatAlert.identityRefused => texts.messagesIdentityRefusedText,
      ChatAlert.peerChoiceNeeded => texts.messagesPeerChoiceText,
      ChatAlert.peerUnconfirmed => texts.messagesPeerUnconfirmedText,
    };
  }

  /// The label of the button that opens what the user can do about it;
  /// `null` where there is nothing to do.
  String? wayOut(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (this) {
      ChatAlert.extraAccount || ChatAlert.identityUpdating => null,
      ChatAlert.identityChanged ||
      ChatAlert.peerUnconfirmed => texts.messagesContactCheck,
      ChatAlert.identityRefused => texts.messagesContactWhy,
      ChatAlert.peerChoiceNeeded => texts.messagesChoose,
    };
  }

  /// Whether nothing goes to the peer before the user has dealt with it.
  bool get stopsSending => switch (this) {
    ChatAlert.extraAccount || ChatAlert.identityUpdating => false,
    ChatAlert.identityChanged ||
    ChatAlert.identityRefused ||
    ChatAlert.peerChoiceNeeded ||
    ChatAlert.peerUnconfirmed => true,
  };

  /// How serious it is. "They are updating" passes by itself.
  Tone get tone => switch (this) {
    ChatAlert.identityUpdating => Tone.info,
    ChatAlert.extraAccount || ChatAlert.identityRefused => Tone.danger,
    ChatAlert.identityChanged ||
    ChatAlert.peerChoiceNeeded ||
    ChatAlert.peerUnconfirmed => Tone.warning,
  };
}
