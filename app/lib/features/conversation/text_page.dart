// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import 'l10n/conversation_localizations.dart';
import 'message_text.dart';

/// All of a very long message.
class MessageTextPage extends StatelessWidget {
  const MessageTextPage({super.key, required this.message});

  /// The message, a text.
  final MessageView message;

  @override
  Widget build(BuildContext context) => UsirPage(
    title: ConversationLocalizations.of(context).conversationWholeTextTitle,
    children: [
      if (message.content case MessageContent_Text(
        :final text,
        :final mentions,
      ))
        SelectionArea(
          child: MessageText(text: text, mentions: mentions),
        ),
    ],
  );
}
