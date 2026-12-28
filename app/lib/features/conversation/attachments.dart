// SPDX-License-Identifier: AGPL-3.0-only

import '../../core_api/generated/api/conversation.dart';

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

/// Where [file], which is in [message], is for whoever wants to see or hear
/// it. One that leaves is here, however far it is on its way out. An own one
/// from before this phone is like those of others: it has to come first.
AttachmentState stateHere(MessageView message, AttachmentInfo file) =>
    isLeaving(message) && file.state is! AttachmentState_Gone
    ? const AttachmentState.local()
    : file.state;

/// The file of [content]; `null` for a text, and for one that this phone
/// cannot tell anything about.
AttachmentInfo? attachmentOf(MessageContent content) => switch (content) {
  MessageContent_File(:final file) ||
  MessageContent_Image(:final file) ||
  MessageContent_Voice(:final file) => file,
  _ => null,
};
