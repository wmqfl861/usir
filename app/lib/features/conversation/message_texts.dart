// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_values.dart';
import '../../shell/system_services.dart';
import '../common/common.dart';
import 'attachments.dart';
import 'l10n/conversation_localizations.dart';

/// Puts an error into words.
typedef DescribeError = String Function(BuildContext context, UsirError error);

/// What to tell the user about [error] where they send, fetch or save a file.
/// What has nothing to do with files is for [otherwise].
String fileErrorText(
  BuildContext context,
  UsirError error, {
  DescribeError otherwise = errorText,
}) {
  final texts = ConversationLocalizations.of(context);
  final params = error.params;
  String size(int? bytes) => bytes == null ? 'none' : byteSize(context, bytes);
  return switch (error.code) {
    SystemErrorCodes.fileUnreadable => texts.conversationFileUnreadable,
    UsirErrorCodes.mediaTooLarge || _tooLargeForChat
        when params?.maxBytes == 0 =>
      texts.conversationRouteNoFiles,
    UsirErrorCodes.mediaTooLarge ||
    _tooLargeForChat => texts.conversationFileTooLarge(size(params?.maxBytes)),
    _notAsSent => texts.conversationFileNotAsSent,
    fileEmpty => texts.conversationFileEmpty,
    UsirErrorCodes.mediaClaimExpired => texts.conversationFileExpired,
    UsirErrorCodes.mediaQuotaExceeded => switch (params?.scope) {
      'community' => texts.conversationSpaceCommunity(size(params?.limitBytes)),
      'member' => texts.conversationSpaceMember(size(params?.limitBytes)),
      'account' => texts.conversationSpaceAccount(size(params?.limitBytes)),
      _ => texts.conversationSpaceUnknown,
    },
    _ => otherwise(context, error),
  };
}

/// No way to the peer of the private chat that there is now takes a file this
/// large (`core/usir-ffi/src/api/conversation.rs`).
const _tooLargeForChat = 'USIR_CHAT_FILE_TOO_LARGE';

/// The server gave another file than the message tells of (`usir_media`).
const _notAsSent = 'USIR_FILE_NOT_AS_SENT';

/// There is nothing in the file that is to go (`usir_media`).
const fileEmpty = 'USIR_FILE_EMPTY';

/// What to say in place of the file of a message that says [content] when it
/// is gone, or when it is only not here and comes from no [source].
String goneText(
  BuildContext context,
  MessageContent content,
  ContentSource source,
) {
  final texts = ConversationLocalizations.of(context);
  return switch ((content, _lacking(content, source))) {
    (MessageContent_Image(), final place) => switch (place) {
      ContentSource.outside => texts.conversationImageGone,
      ContentSource.thisPhone => texts.conversationPhoneNoImage,
      ContentSource.archive => texts.conversationArchiveNoImage,
    },
    (MessageContent_Voice(), final place) => switch (place) {
      ContentSource.outside => texts.conversationVoiceGone,
      ContentSource.thisPhone => texts.conversationPhoneNoVoice,
      ContentSource.archive => texts.conversationArchiveNoVoice,
    },
    (_, final place) => switch (place) {
      ContentSource.outside => texts.conversationFileGone,
      ContentSource.thisPhone => texts.conversationPhoneNoFile,
      ContentSource.archive => texts.conversationArchiveNoFile,
    },
  };
}

/// The same for an image of which the small version shows.
String onlySmallText(
  BuildContext context,
  MessageContent content,
  ContentSource source,
) {
  final texts = ConversationLocalizations.of(context);
  return switch (_lacking(content, source)) {
    ContentSource.outside => texts.conversationImageGone,
    ContentSource.thisPhone => texts.conversationPhoneOnlySmall,
    ContentSource.archive => texts.conversationArchiveOnlySmall,
  };
}

/// Where the file of a message that says [content] is missing: everywhere
/// ([ContentSource.outside]), or as far as anybody here knows only in [source].
ContentSource _lacking(MessageContent content, ContentSource source) =>
    source == ContentSource.thisPhone &&
        attachmentOf(content)?.state is AttachmentState_Gone
    ? ContentSource.outside
    : source;

/// What the core library does not find on this phone.
const _notHere = 'USIR_CLIENT_NOT_FOUND';

/// That a file did not come, for a line below it. It says why when trying
/// again is not enough.
String downloadFailedText(BuildContext context, UsirError error) {
  final texts = ConversationLocalizations.of(context);
  return switch (error.code) {
    CoreErrorCodes.archiveStorageFull => texts.conversationDownloadNoSpace,
    _notAsSent => texts.conversationDownloadNotAsSent,
    _ => texts.conversationDownloadFailed,
  };
}

/// Whether it is no use to ask again for the small version of an image that
/// did not come because of [error]. The image itself can come even so.
bool hasNoPreview(Object error) => switch (error) {
  UsirError(code: _notAsSent) => true,
  UsirError(:final kind) => switch (kind) {
    ErrorKind.unsupported ||
    ErrorKind.notFound ||
    ErrorKind.unauthorized ||
    ErrorKind.forbidden ||
    ErrorKind.invalidInput => true,
    _ => false,
  },
  // It has come, and the phone cannot draw it.
  _ => true,
};

/// Which way a file goes that the user sends now, and how large it may be; or
/// why none can go. The files of a channel all go through the server.
String routeText(
  BuildContext context,
  FileRoute route, {
  required bool inChannel,
}) {
  final texts = ConversationLocalizations.of(context);
  final limit = switch (route.maxBytes) {
    null => 'none',
    final bytes => byteSize(context, bytes.toInt()),
  };
  return switch (route.path) {
    _ when route.maxBytes == BigInt.zero => texts.conversationRouteNoFiles,
    MessagePath.direct => texts.conversationRouteDirect(limit),
    MessagePath.relayed => texts.conversationRouteRelayed(limit),
    MessagePath.server => texts.conversationRouteServer(limit),
    null when inChannel => texts.conversationRouteServer(limit),
    null => texts.conversationRouteWaits,
  };
}

/// How the messages of a private chat travel, with the same words and icons
/// everywhere. Null stands for one that waits on this phone.
extension MessagePathTexts on MessagePath? {
  /// In a word.
  String label(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      MessagePath.direct => texts.conversationDirect,
      MessagePath.relayed => texts.conversationRelayed,
      MessagePath.server => texts.conversationViaServer,
      null => texts.conversationWaiting,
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

/// The server did not answer when a message went to a channel, and would take
/// it for another one by now. So only the user can send it again
/// (`core/usir-ffi/src/api/conversation.rs`).
const mayBeSentCode = 'USIR_CHANNEL_MAY_BE_SENT';

/// How far a message of the user is, with the same words and icons
/// everywhere.
extension SendStateTexts on SendState {
  /// Whether nobody knows if others have it.
  bool get mayBeSent => switch (this) {
    SendState_Failed(error: UsirError(code: mayBeSentCode)) => true,
    _ => false,
  };

  /// In a word.
  String label(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      _ when mayBeSent => texts.conversationMayBeSent,
      SendState_Sending() => texts.conversationSending,
      SendState_Waiting() => texts.conversationWaiting,
      SendState_AsksForServer() => texts.conversationAsks,
      SendState_Sent() => texts.conversationSent,
      SendState_Delivered() => texts.conversationDelivered,
      SendState_NotReceived() => texts.conversationNotReceived,
      SendState_Failed() => texts.conversationFailed,
      SendState_NotRecalled() => texts.conversationNotRecalled,
    };
  }

  /// As a picture beside the word.
  IconData get icon => switch (this) {
    _ when mayBeSent => Icons.help_outline,
    SendState_Sending() => Icons.arrow_upward,
    SendState_Waiting() => Icons.schedule,
    SendState_AsksForServer() => Icons.help_outline,
    SendState_Sent() => Icons.check,
    SendState_Delivered() => Icons.done_all,
    SendState_NotReceived() => Icons.undo,
    SendState_Failed() || SendState_NotRecalled() => Icons.error_outline,
  };

  /// What stands out: it needs the user, did not arrive, or is still there.
  Tone? get tone => switch (this) {
    _ when mayBeSent => Tone.warning,
    SendState_AsksForServer() || SendState_NotReceived() => Tone.warning,
    SendState_Failed() || SendState_NotRecalled() => Tone.danger,
    _ => null,
  };

  /// What the button says that sends it now ([MessageAction.sendNow]).
  String sendLabel(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      _ when mayBeSent => texts.conversationSendAgain,
      SendState_Failed() => CommonLocalizations.of(context).commonRetry,
      _ => texts.conversationSendNow,
    };
  }

  /// Why it has not arrived or is still there, and what comes next; `null`
  /// when there is nothing to say. [describe] puts an error into words. A
  /// message that [hasFile] may lack that on this phone.
  String? explanation(
    BuildContext context,
    DescribeError describe, {
    required bool hasFile,
  }) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      SendState_Waiting(:final reason) => switch (reason) {
        WaitReason.network => texts.conversationWaitsForNetwork,
        WaitReason.myChoice => texts.conversationWaitsByMyChoice,
        WaitReason.peerChoice => texts.conversationWaitsByPeerChoice,
        WaitReason.bothChoices => texts.conversationWaitsByBothChoices,
        WaitReason.peerChoiceUnknown => texts.conversationWaitsForPeerChoice,
        WaitReason.peerIdentity => texts.conversationWaitsForIdentity,
        WaitReason.largeFile => texts.conversationWaitsForLargeFile,
        WaitReason.peerDownload => texts.conversationWaitsForDownload,
        WaitReason.fromBackup => texts.conversationWaitsFromBackup,
      },
      SendState_AsksForServer() => texts.conversationAsksText,
      SendState_NotReceived() => texts.conversationNotReceivedText,
      SendState_Failed(error: UsirError(code: _notHere)) when hasFile =>
        texts.conversationFileNotHere,
      SendState_Failed(:final error) => describe(context, error),
      SendState_NotRecalled(:final error) => texts.conversationNotRecalledText(
        describe(context, error),
      ),
      SendState_Sending() || SendState_Sent() || SendState_Delivered() => null,
    };
  }
}

/// [text] without line breaks and wide gaps, for a row that shows its start.
String oneLine(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();

/// The longest name of a file; longer ones are cut.
const maxFileName = 255;

/// A message on one line: the start of its [text], or a word for what it is.
String messageOnOneLine(BuildContext context, PreviewKind kind, String? text) {
  final texts = ConversationLocalizations.of(context);
  final start = oneLine(text ?? '');
  return switch (kind) {
    PreviewKind.text => start,
    PreviewKind.image => texts.conversationImage,
    PreviewKind.voice => texts.conversationVoice,
    PreviewKind.video => texts.conversationVideo,
    PreviewKind.file =>
      texts.conversationFile(nameLine(text, length: maxFileName) ?? '').trim(),
    PreviewKind.recalled => texts.conversationRecalled,
    PreviewKind.unknown => texts.conversationUnknownKind,
  };
}

/// What a message says, on one line.
String contentOnOneLine(BuildContext context, MessageContent content) {
  final (kind, text) = switch (content) {
    MessageContent_Text(:final text) => (PreviewKind.text, text),
    MessageContent_Image() => (PreviewKind.image, null),
    MessageContent_Voice() => (PreviewKind.voice, null),
    MessageContent_File(:final file) => (PreviewKind.file, file.name),
    MessageContent_Recalled() => (PreviewKind.recalled, null),
    _ => (PreviewKind.unknown, null),
  };
  return messageOnOneLine(context, kind, text);
}

/// What the app calls somebody else who sent a message.
String nameOfSender(
  BuildContext context,
  String? name, {
  required bool inChannel,
}) {
  final texts = ConversationLocalizations.of(context);
  return nameLine(name) ??
      (inChannel ? texts.conversationNameless : texts.conversationPeer);
}

/// When [message] was sent. With [dated] the day is not the one that the
/// lines above it say.
String sentAtText(
  BuildContext context,
  MessageView message, {
  required bool dated,
}) {
  final time = DateTime.fromMillisecondsSinceEpoch(message.sentAtMs);
  return dated ? fullTime(context, time) : timeOfDay(context, time);
}

/// The line in place of a message that nobody vouches for.
String unvouchedText(BuildContext context, UnvouchedReason reason) {
  final texts = ConversationLocalizations.of(context);
  return switch (reason) {
    UnvouchedReason.notEncrypted => texts.conversationNotEncrypted,
    UnvouchedReason.unknownDevice => texts.conversationUnknownDevice,
  };
}

/// The line in place of a message that was taken back. [name] is the name of
/// its sender in a channel, `null` in a private chat.
String recalledText(
  BuildContext context,
  RecalledBy by, {
  required bool outgoing,
  required String? name,
}) {
  final texts = ConversationLocalizations.of(context);
  return switch (by) {
    RecalledBy.sender when outgoing => texts.conversationRecalledOwn,
    RecalledBy.sender when name == null => texts.conversationRecalledPeer,
    RecalledBy.sender => texts.conversationRecalledBy(name!),
    RecalledBy.admin when outgoing => texts.conversationDeletedOwn,
    RecalledBy.admin => texts.conversationDeletedByAdmin,
    RecalledBy.operator_ => texts.conversationDeletedByOperator,
  };
}

/// The line about something that happened in a conversation.
String noteText(BuildContext context, TimelineNote note) {
  final texts = ConversationLocalizations.of(context);
  switch (note) {
    case TimelineNote_ChatStarted():
      return texts.conversationChatStarted;
    case TimelineNote_PeerLeft():
      return texts.conversationPeerLeft;
    case TimelineNote_ServerBlocked():
      return texts.conversationServerBlocked;
    case TimelineNote_PeerConfirmed():
      return texts.conversationPeerConfirmed;
    case TimelineNote_Member(
      :final name,
      :final others,
      :final change,
      :final byOperator,
    ):
      final known = nameLine(name);
      final one = known ?? texts.conversationSomebody;
      final all = known == null
          ? texts.conversationMembersUnnamed(others + 1)
          : texts.conversationMembers(known, others, others + 1);
      final what = switch (change) {
        MemberChange.invited => texts.conversationMemberInvited(all),
        MemberChange.joined => texts.conversationMemberJoined(one),
        MemberChange.left => texts.conversationMemberLeft(one),
        MemberChange.removed => texts.conversationMemberRemoved(all),
        MemberChange.banned => texts.conversationMemberBanned(all),
      };
      return byOperator ? texts.conversationByOperator(what) : what;
    case TimelineNote_ChannelRenamed(:final name):
      return texts.conversationChannelRenamed(nameLine(name) ?? '');
    case TimelineNote_Encrypted():
      return texts.conversationEncrypted;
  }
}

/// The line above the first message there is.
String historyStartText(BuildContext context, HistoryStart start) {
  final texts = ConversationLocalizations.of(context);
  return switch (start) {
    HistoryStart_Beginning() => texts.conversationBeginning,
    HistoryStart_Deleted() => texts.conversationHistoryDeleted,
    HistoryStart_Joined(:final reason) => switch (reason) {
      SinceJoinedReason.historyOff => texts.conversationHistoryOff,
      SinceJoinedReason.withoutHistoryKeys =>
        texts.conversationHistoryWithoutKeys,
    },
    HistoryStart_Archive() => texts.conversationArchiveStart,
  };
}

/// Builds on the sentence why the user cannot write in a conversation. The
/// conversation does not say why an account can only be read: the operator of
/// its server may have suspended it.
class WhyNoSending extends StatelessWidget {
  const WhyNoSending({
    super.key,
    required this.reason,
    required this.builder,
    this.text = noSendText,
  });

  /// What the conversation says.
  final NoSendReason reason;

  /// Builds on the sentence.
  final Widget Function(BuildContext context, String text) builder;

  /// Puts the other reasons into words.
  final String Function(BuildContext context, NoSendReason reason) text;

  @override
  Widget build(BuildContext context) => switch (reason) {
    NoSendReason_AccountReadOnly() => CoreValue(
      stream: (core) => core.sessionState(),
      builder: (context, session) => builder(
        context,
        session?.isSuspended ?? false
            ? ConversationLocalizations.of(context).conversationSuspended
            : text(context, reason),
      ),
    ),
    _ => builder(context, text(context, reason)),
  };
}

/// What a file of a private chat waits for that only the peer's phone has.
/// While [noSend] is about the peer nothing comes from there, whether or not
/// they open the app.
String pausedText(BuildContext context, NoSendReason? noSend) {
  final texts = ConversationLocalizations.of(context);
  return switch (noSend) {
    NoSendReason_PeerBlocked() => texts.conversationPausedBlocked,
    NoSendReason_ChatAlert() => texts.conversationPausedIdentity,
    _ => texts.conversationPaused,
  };
}

/// Why the user cannot write in a conversation, but see [WhyNoSending]. What
/// a private chat knows better, its page says itself.
String noSendText(BuildContext context, NoSendReason reason) {
  final texts = ConversationLocalizations.of(context);
  return switch (reason) {
    NoSendReason_AdminsOnly() => texts.conversationAdminsOnly,
    NoSendReason_MutedAll() => texts.conversationMutedAll,
    NoSendReason_Muted(:final untilMs) => texts.conversationMuted(
      fullTime(context, DateTime.fromMillisecondsSinceEpoch(untilMs)),
    ),
    NoSendReason_CommunityClosing() => texts.conversationCommunityClosing,
    NoSendReason_NotInChannel() => texts.conversationNotInChannel,
    NoSendReason_AccountReadOnly() => texts.conversationReadOnly,
    NoSendReason_Archive() => texts.conversationArchive,
    NoSendReason_ChatNotActive() ||
    NoSendReason_PeerBlocked() ||
    NoSendReason_ChatAlert() => texts.conversationClosed,
  };
}

/// The line above the first message of a [day].
String dayText(BuildContext context, DateTime day) =>
    DateUtils.isSameDay(day, clock.now())
    ? ConversationLocalizations.of(context).conversationToday
    : listTime(context, day);
