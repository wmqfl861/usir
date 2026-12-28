// SPDX-License-Identifier: AGPL-3.0-only

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';

/// Whether the user sends [message] from this phone and it has not left yet.
bool isLeaving(MessageView message) => switch (message.sending) {
  null ||
  SendState_Sent() ||
  SendState_Delivered() ||
  SendState_NotRecalled() => false,
  SendState_Sending() ||
  SendState_Waiting() ||
  SendState_AsksForServer() ||
  SendState_NotReceived() ||
  SendState_Failed() => true,
};

/// Whether somebody vouches for [message]. In a private chat, one that somebody
/// vouches for takes the place of the same one that nobody did, and has files
/// of its own: nothing that came with the first may be shown with it.
bool isVouchedFor(MessageView message) => message.unproven == null;

/// Where the messages and files of a conversation come from that are not here
/// yet.
enum ContentSource {
  /// From servers and other phones.
  outside,

  /// From nowhere: nobody is logged in on this phone, which shows what it
  /// has.
  thisPhone,

  /// From nowhere: the conversation is in an archive
  /// ([NoSendReason.archive]). What that does not have may still be elsewhere,
  /// such as on the phone that it comes from.
  archive;

  /// Whether something did not come with [error] because it would have to
  /// come from nowhere. There is no use in trying that again.
  bool explains(UsirError error) => switch (this) {
    outside => false,
    thisPhone => error.kind == ErrorKind.unauthorized,
    archive => error.kind == ErrorKind.unsupported,
  };
}

/// How far [file], which is in [message], is on its way: out where the user
/// sends it, and here everywhere else. One that would have to come from
/// nowhere is gone.
AttachmentState stateOf(
  MessageView message,
  AttachmentInfo file,
  ContentSource source,
) => switch (file.state) {
  final state
      when source == ContentSource.outside ||
          state is AttachmentState_Local ||
          isLeaving(message) =>
    state,
  _ => const AttachmentState.gone(),
};

/// Where [file] is for whoever wants to see or hear it, which is otherwise
/// what [stateOf] says: one that leaves is here, however far it is on its way
/// out. An own one from before this phone is like those of others: it has to
/// come first.
AttachmentState stateHere(
  MessageView message,
  AttachmentInfo file,
  ContentSource source,
) => isLeaving(message) && file.state is! AttachmentState_Gone
    ? const AttachmentState.local()
    : stateOf(message, file, source);

/// The file of [content]; `null` for a text, and for one that this phone
/// cannot tell anything about.
AttachmentInfo? attachmentOf(MessageContent content) => switch (content) {
  MessageContent_File(:final file) ||
  MessageContent_Image(:final file) ||
  MessageContent_Voice(:final file) => file,
  _ => null,
};
