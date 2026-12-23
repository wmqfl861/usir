// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'chat_texts.dart';
import 'choose_peer_page.dart';
import 'identity_panel.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';

/// Opens what the phone knows about who the peer of [chat] is; where it does
/// not know which account that is, the page on which the user says so.
Future<void> openIdentity(BuildContext context, ChatSummary chat) =>
    openPage<void>(
      context,
      chat.alerts.contains(ChatAlert.peerChoiceNeeded)
          ? ChoosePeerPage(chatId: chat.chatId)
          : ContactPage(chatId: chat.chatId),
    );

/// Whether the phone can be sure who the peer of a private chat is, and what
/// the user can do when it is not.
class ContactPage extends StatelessWidget {
  const ContactPage({super.key, required this.chatId});

  /// The chat.
  final String chatId;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ChatValue(
      chatId: chatId,
      builder: (context, chat, {required loaded}) => chat == null
          ? UsirPage.custom(
              title: texts.messagesContact,
              body: loaded
                  ? PagePlaceholder(
                      icon: Icons.chat_bubble_outline,
                      title: texts.messagesGone,
                    )
                  : const PageLoading(),
            )
          : UsirPage(
              title: texts.messagesContact,
              children: [
                ProfileHeader(
                  avatar: ChatAvatar(
                    chat: chat,
                    size: ProfileHeader.avatarSize,
                  ),
                  name: chatName(context, chat),
                ),
                if (chat.peerUserId case final id?)
                  Section(
                    children: [
                      CopyRow(title: texts.messagesAccountId, value: id),
                    ],
                  ),
                IdentityPanel(
                  contact: ContactRef.chat(chatId: chatId),
                  name: chat.peerName,
                  // Back to the chat, where the field for writing is again.
                  onConfirmed: () => closePage(context),
                ),
              ],
            ),
    );
  }
}
