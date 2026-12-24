// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../common/common.dart';
import '../reports/l10n/reports_localizations.dart';
import 'attachments.dart';
import 'l10n/conversation_localizations.dart';
import 'outside.dart';

/// What the user can do with a message.
enum MessageChoice {
  copy,
  open,
  keep,
  toPhotos,
  quote,
  forward,
  sendNow,
  allowServer,
  recall,
  report,
  delete,
}

/// Something that the user can do with a message only where it is, such as
/// pinning an announcement: the page around the conversation adds it to the
/// menu.
class MessageCommand {
  const MessageCommand({
    required this.label,
    required this.icon,
    required this.run,
  });

  /// What it does, in a word or two.
  final String label;

  /// A picture beside the words.
  final IconData icon;

  /// Does it. When it fails, the conversation says so.
  final Future<void> Function() run;
}

/// Lets the user choose what to do with [message]: a [MessageChoice], or one
/// of the [more] commands. `null` when they choose nothing, and when there is
/// nothing to choose. [forwards] and [reports] say whether there is a way to
/// forward it, and one to report it.
Future<Object?> chooseForMessage(
  BuildContext context,
  MessageView message, {
  bool forwards = false,
  bool reports = false,
  List<MessageCommand> more = const [],
}) async {
  final texts = ConversationLocalizations.of(context);
  final can = message.actions.contains;
  final choices = <Choice<Object>>[
    if (message.content is MessageContent_Text)
      Choice(
        value: MessageChoice.copy,
        label: texts.conversationCopy,
        icon: Icons.copy,
      ),
    if (mayOpen(message))
      Choice(
        value: MessageChoice.open,
        label: texts.conversationOpen,
        icon: Icons.open_in_new,
      ),
    if (message.content is MessageContent_File && isKeptHere(message))
      Choice(
        value: MessageChoice.keep,
        label: texts.conversationSave,
        icon: Icons.save_outlined,
      ),
    if (message.content is MessageContent_Image && isKeptHere(message))
      Choice(
        value: MessageChoice.toPhotos,
        label: texts.conversationToPhotos,
        icon: Icons.save_alt,
      ),
    if (can(MessageAction.quote))
      Choice(
        value: MessageChoice.quote,
        label: texts.conversationQuote,
        icon: Icons.format_quote,
      ),
    if (forwards && mayForward(message))
      Choice(
        value: MessageChoice.forward,
        label: texts.conversationForward,
        icon: Icons.shortcut,
      ),
    for (final command in more)
      Choice(value: command, label: command.label, icon: command.icon),
    if (can(MessageAction.sendNow))
      Choice(
        value: MessageChoice.sendNow,
        label: message.sending is SendState_Failed
            ? CommonLocalizations.of(context).commonRetry
            : texts.conversationSendNow,
        icon: Icons.send_outlined,
      ),
    if (can(MessageAction.allowServer))
      Choice(
        value: MessageChoice.allowServer,
        label: texts.conversationAllowServer,
        icon: Icons.cloud_upload_outlined,
      ),
    if (can(MessageAction.recall))
      Choice(
        value: MessageChoice.recall,
        label: texts.conversationRecall,
        icon: Icons.undo,
      ),
    if (reports && can(MessageAction.report))
      Choice(
        value: MessageChoice.report,
        label: ReportsLocalizations.of(context).reportsReport,
        icon: Icons.flag_outlined,
      ),
    if (can(MessageAction.delete))
      Choice(
        value: MessageChoice.delete,
        label: texts.conversationDelete,
        icon: Icons.delete_outline,
        danger: true,
      ),
  ];
  if (choices.isEmpty) return null;
  return choose(context, choices: choices);
}

/// Whether the user can send the content of [message] on. This phone has to
/// know what it is, and a file has to be somewhere.
bool mayForward(MessageView message) =>
    message.actions.contains(MessageAction.forward) &&
    switch (message.content) {
      MessageContent_Text() => true,
      final content => switch (attachmentOf(content)) {
        null => false,
        final file => file.state is! AttachmentState_Gone,
      },
    };

/// Asks whether to take [message] back. One that never left the phone goes
/// without a question: nobody has it.
Future<bool> confirmRecall(BuildContext context, MessageView message) async {
  switch (message.sending) {
    case SendState_Waiting() || SendState_AsksForServer() || SendState_Failed():
      return true;
    default:
  }
  final texts = ConversationLocalizations.of(context);
  return confirm(
    context,
    title: texts.conversationRecallTitle,
    text: texts.conversationRecallText,
    confirmLabel: texts.conversationRecall,
    danger: true,
  );
}

/// Asks whether to delete a message for everyone.
Future<bool> confirmDelete(BuildContext context) {
  final texts = ConversationLocalizations.of(context);
  return confirm(
    context,
    title: texts.conversationDeleteTitle,
    text: texts.conversationRecallText,
    confirmLabel: texts.conversationDelete,
    danger: true,
  );
}
