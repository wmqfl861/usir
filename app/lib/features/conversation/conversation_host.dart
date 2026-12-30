// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import 'attachments.dart';
import 'voice_playback.dart';

/// Messages that a page shows and that change meanwhile.
abstract interface class ShownMessages implements Listenable {
  /// The message [messageId] as it is now; `null` when it is not among them.
  MessageView? message(String messageId);
}

/// Lets the user choose where the content of [message] goes on to, and sends
/// it. It is one of [messages], and its file is with [host].
typedef Forward = void Function(
  BuildContext context, {
  required MessageView message,
  required ShownMessages messages,
  required FileHost host,
});

/// What the files and images of messages ask of the page around them.
abstract interface class FileHost {
  /// The conversation. It is there for as long as the messages are.
  Conversation get conversation;

  /// Names it among all conversations.
  String get conversationId;

  /// Where that comes from which is not here yet.
  ContentSource get source;

  /// What to tell the user about an error.
  String describe(BuildContext context, UsirError error);

  /// What a file waits for that only the peer's phone has.
  String whyPaused(BuildContext context);

  /// Fetches the file of [message].
  void download(MessageView message);

  /// Stops fetching it.
  void cancelDownload(MessageView message);

  /// Lets the user send the content of a message on, from the page around the
  /// context; `null` where they cannot.
  void Function(BuildContext context, MessageView message)? get onForward;
}

/// Which messages the user picks in a conversation where they do that, and
/// nothing else: a tap on a message picks it, or takes it out again. It
/// tells its listeners when that changes.
abstract interface class MessageChoosing implements Listenable {
  /// Whether [message] is one that can be picked.
  bool offers(MessageView message);

  /// Whether [message] is picked.
  bool has(MessageView message);

  /// Picks [message], which it [offers], or takes it out again.
  void toggle(MessageView message);
}

/// How far the user is with asking the peer of a private chat to open the
/// app: whether the reminder is on its way to the server, and when the last
/// one went there from this page. Nobody learns more about it.
typedef Nudged = ({bool running, DateTime? at});

/// What the messages of a conversation ask of the page around them.
abstract interface class ConversationHost implements FileHost {
  /// How the user picks messages; `null` where they do everything else with
  /// them.
  MessageChoosing? get choosing;

  /// Whether each message says who sent it, as in a channel.
  bool get showsSenders;

  /// Opens the page about who sent a message, where there is one.
  ValueChanged<MessageSender>? get onSender;

  /// Mentions who sent a message in what the user writes, where they can.
  ValueChanged<MessageSender>? get onMention;

  /// Shows what the user can do with [message].
  void openMenu(MessageView message);

  /// Says why the operator of a server deleted a message of the user; `null`
  /// where nobody knows.
  ValueChanged<MessageView>? get onWhyDeleted;

  /// Shows an image as large as the screen.
  void openImage(MessageView message);

  /// Opens the file of [message] in another app, or lets the user keep it
  /// where it is one that this app does not hand on.
  void openFile(MessageView message);

  /// The message whose file or image is on its way out of the app, for which
  /// a large one takes a while.
  ValueListenable<String?> get goesOut;

  /// What the user listens to.
  VoicePlayback get voices;

  /// Plays a voice message, or pauses it when it plays.
  void playVoice(MessageView message);

  /// Shows all of a very long text.
  void openText(MessageView message);

  /// Goes to a message, wherever it is.
  void goTo(String messageId);

  /// Answers whether [message] may go through the server.
  void answer(MessageView message, {required bool allow});

  /// Sends a message that waits for the user, or failed.
  void sendNow(MessageView message);

  /// Takes a message of the user back once more that the server has not
  /// deleted. They were sure before.
  void recallAgain(MessageView message);

  /// Asks the peer of a private chat to open the app, for the messages that
  /// wait for that; `null` where the user cannot.
  VoidCallback? get onNudge;

  /// What has come of that.
  ValueListenable<Nudged> get nudged;

  /// Fetches the messages that are missing at a gap.
  void fillGap(String gapId);
}
