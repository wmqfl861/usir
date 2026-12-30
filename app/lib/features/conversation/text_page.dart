// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import 'conversation_host.dart';
import 'l10n/conversation_localizations.dart';
import 'message_text.dart';

/// All of a very long message.
class MessageTextPage extends StatelessWidget {
  const MessageTextPage({super.key, required this.message, this.messages});

  /// The message, a text.
  final MessageView message;

  /// The messages that it is one of, where they tell when it goes.
  final ShownMessages? messages;

  @override
  Widget build(BuildContext context) => switch (messages) {
    null => _page(context, message),
    final messages => ListenableBuilder(
      listenable: messages,
      builder: (context, _) =>
          _page(context, messages.message(message.messageId) ?? message),
    ),
  };

  Widget _page(BuildContext context, MessageView message) {
    final texts = ConversationLocalizations.of(context);
    if (message.content case MessageContent_Text(
      :final text,
      :final mentions,
    )) {
      return UsirPage(
        title: texts.conversationWholeTextTitle,
        children: [
          SelectionArea(
            child: MessageText(text: text, mentions: mentions),
          ),
        ],
      );
    }
    return UsirPage.custom(
      title: texts.conversationWholeTextTitle,
      body: PagePlaceholder(
        icon: Icons.speaker_notes_off_outlined,
        title: texts.conversationGoneMeanwhile,
      ),
    );
  }
}
