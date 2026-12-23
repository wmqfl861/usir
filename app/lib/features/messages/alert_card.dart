// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import 'chat_texts.dart';
import 'contact_page.dart';

/// What is wrong with the safety of a private chat, and the way to what the
/// user can do about it.
class ChatAlertCard extends StatelessWidget {
  const ChatAlertCard({
    super.key,
    required this.chat,
    required this.alert,
    this.readOnly = false,
  });

  /// The chat.
  final ChatSummary chat;

  /// What is wrong.
  final ChatAlert alert;

  /// Whether the account can only be read: then there is nothing to do.
  final bool readOnly;

  @override
  Widget build(BuildContext context) => NoticeCard(
    key: Key('alert.${alert.name}'),
    tone: alert.tone,
    title: alert.title(context),
    text: alert.explanation(context),
    actions: [
      if (alert.wayOut(context) case final label? when !readOnly)
        UsirButton(
          key: Key('alert.${alert.name}.open'),
          label: label,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: () => openIdentity(context, chat),
        ),
    ],
  );
}
