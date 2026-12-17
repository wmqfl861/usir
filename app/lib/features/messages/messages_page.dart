// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'l10n/messages_localizations.dart';

/// The Messages tab: the private chats. A placeholder until WP8 builds it
/// on `ChatsApi`.
class MessagesPage extends StatelessWidget {
  const MessagesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(texts.messagesTitle)),
      body: Center(child: Text(texts.messagesEmpty)),
    );
  }
}
