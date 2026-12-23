// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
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

  /// The peer's identity changed, and the user has not confirmed it.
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
    ChatErrorCodes.identityUnconfirmed => texts.messagesErrorIdentityChanged,
    ChatErrorCodes.identityUpdating => texts.messagesErrorIdentityUpdating(
      wait(const Duration(minutes: 1)),
    ),
    ChatErrorCodes.identityRefused => texts.messagesErrorIdentityRefused,
    UsirErrorCodes.dmRequestLimitExceeded => texts.messagesErrorRequestLimit(
      wait(const Duration(days: 1)),
    ),
    _ when error.kind == ErrorKind.notFound => texts.messagesErrorGone,
    _ => errorText(context, error),
  };
}

/// What the app calls the peer of [chat]: its name, or its account where it
/// has none.
String chatName(BuildContext context, ChatSummary chat) =>
    _nameOr(chat.peerName) ??
    chat.peerUserId ??
    MessagesLocalizations.of(context).messagesNameless;

/// What the app calls [blocked].
String blockedName(BuildContext context, BlockedAccount blocked) =>
    _nameOr(blocked.name) ??
    blocked.userId ??
    MessagesLocalizations.of(context).messagesNameless;

/// Names come from other phones; one of spaces is none.
String? _nameOr(String? name) =>
    name == null || name.trim().isEmpty ? null : name;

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

/// How the messages of a private chat travel, with the same words and icons
/// everywhere. Null stands for one that waits on this phone.
extension MessagePathTexts on MessagePath? {
  /// In a word.
  String label(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (this) {
      MessagePath.direct => texts.messagesDirect,
      MessagePath.relayed => texts.messagesRelayed,
      MessagePath.server => texts.messagesViaServer,
      null => texts.messagesWaiting,
    };
  }

  /// As a picture beside the word.
  IconData get icon => switch (this) {
    MessagePath.direct => Icons.bolt,
    MessagePath.relayed => Icons.swap_horiz,
    MessagePath.server => Icons.cloud_outlined,
    null => Icons.schedule,
  };
}

/// [text] without line breaks and wide gaps, for a row that shows its start.
String oneLine(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();

/// The latest message of a chat, on one line.
String previewText(BuildContext context, ChatPreview preview) {
  final texts = MessagesLocalizations.of(context);
  final text = oneLine(preview.text ?? '');
  final what = switch (preview.kind) {
    PreviewKind.text => text,
    PreviewKind.image => texts.messagesImage,
    PreviewKind.voice => texts.messagesVoice,
    PreviewKind.video => texts.messagesVideo,
    PreviewKind.file => texts.messagesFile(text).trim(),
    PreviewKind.recalled =>
      preview.outgoing ? texts.messagesRecalledOwn : texts.messagesRecalledPeer,
    PreviewKind.unknown => texts.messagesUnknownKind,
  };
  return preview.outgoing && preview.kind != PreviewKind.recalled
      ? texts.messagesOwn(what)
      : what;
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

  /// How serious it is. "They are updating" passes by itself.
  Tone get tone => switch (this) {
    ChatAlert.identityUpdating => Tone.info,
    ChatAlert.extraAccount || ChatAlert.identityRefused => Tone.danger,
    ChatAlert.identityChanged ||
    ChatAlert.peerChoiceNeeded ||
    ChatAlert.peerUnconfirmed => Tone.warning,
  };
}
