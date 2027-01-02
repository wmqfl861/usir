// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../conversation/opened_conversation.dart';
import '../reports/l10n/reports_localizations.dart';
import '../reports/operator_report_page.dart';
import '../reports/operator_subject.dart';
import 'chat_actions.dart';
import 'chat_texts.dart';
import 'contact_page.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';

/// The details of a private chat: who the peer is, how its messages may
/// travel, blocking and deleting.
class ChatInfoPage extends StatefulWidget {
  const ChatInfoPage({super.key, required this.chatId});

  /// The chat.
  final String chatId;

  @override
  State<ChatInfoPage> createState() => _ChatInfoPageState();
}

class _ChatInfoPageState extends State<ChatInfoPage> {
  final _mute = UserAction();
  final _settings = UserAction();
  final _chat = UserAction();

  @override
  void dispose() {
    _mute.dispose();
    _settings.dispose();
    _chat.dispose();
    super.dispose();
  }

  Future<void> _setMuted(bool muted) => _mute.run(() async {
    final conversation = await CoreScope.of(context)
        .chats()
        .openConversation(chatId: widget.chatId);
    try {
      await conversation.setMuted(muted: muted);
    } finally {
      conversation.letGo();
    }
  });

  Future<void> _onDelete(ChatSummary chat) async {
    final deleted = await deleteChat(context, _chat, chat);
    // The chat's own page is gone with it.
    if (deleted && mounted) backToTabsFrom(context);
  }

  /// Lets the user choose a setting of this chat: on, off, or as the default
  /// of all chats.
  Future<void> _change({
    required String title,
    required bool available,
    required Future<void> Function(bool? value) set,
  }) async {
    final texts = MessagesLocalizations.of(context);
    final chosen = await choose(
      context,
      title: title,
      choices: [
        Choice(
          value: _Choice.follow,
          label: texts.messagesFollow,
          text: texts.messagesFollowText,
        ),
        if (available) Choice(value: _Choice.on, label: texts.messagesOn),
        Choice(value: _Choice.off, label: texts.messagesOff),
      ],
    );
    if (chosen == null || !mounted) return;
    await _settings.run(
      () => set(switch (chosen) {
        _Choice.follow => null,
        _Choice.on => true,
        _Choice.off => false,
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ChatValue(
      chatId: widget.chatId,
      builder: (context, chat, {required loaded}) {
        if (chat == null) {
          return UsirPage.custom(
            title: texts.messagesInfo,
            body: loaded
                ? PagePlaceholder(
                    icon: Icons.chat_bubble_outline,
                    title: texts.messagesGone,
                  )
                : const PageLoading(),
          );
        }
        return LoggedInValue(
          builder: (context, loggedIn) =>
              _details(context, chat, loggedIn: loggedIn),
        );
      },
    );
  }

  Widget _details(
    BuildContext context,
    ChatSummary chat, {
    required bool loggedIn,
  }) {
    final texts = MessagesLocalizations.of(context);
    return UsirPage(
      title: texts.messagesInfo,
      banner: const AccountBanner(),
      children: [
        ProfileHeader(
          avatar: ChatAvatar(chat: chat, size: ProfileHeader.avatarSize),
          name: chatName(context, chat),
        ),
        Section(
          children: [
            if (chat.peerUserId case final id?)
              CopyRow(title: texts.messagesAccountId, value: id),
            SectionRow(
              key: const Key('info.identity'),
              title: texts.messagesContact,
              subtitle: texts.messagesContactRow,
              // It asks the servers.
              onTap: loggedIn ? () => openIdentity(context, chat) : null,
            ),
          ],
        ),
        // Nothing comes or goes in any other chat.
        if (chat.state == ChatState.active) ...[
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.m,
            children: [
              Section(
                children: [
                  SwitchRow(
                    key: const Key('info.mute'),
                    title: texts.messagesMute,
                    subtitle: texts.messagesMuteText,
                    value: chat.muted,
                    onChanged: loggedIn ? _setMuted : null,
                  ),
                ],
              ),
              ActionError(action: _mute, describe: chatErrorText),
            ],
          ),
          CoreValue(
            arguments: [chat.chatId],
            stream: (core) => core.chats().chatSettings(chatId: chat.chatId),
            builder: (context, settings) => settings == null
                ? const SizedBox.shrink()
                : _delivery(context, chat, settings, loggedIn: loggedIn),
          ),
        ],
        Column(
          spacing: Gaps.m,
          children: [
            Section(
              children: [
                if (ReportedChat.offers(chat))
                  ReadOnlyValue(
                    builder: (context, readOnly) => SectionRow(
                      key: const Key('info.report'),
                      title: ReportsLocalizations.of(context).reportsReport,
                      onTap: readOnly
                          ? null
                          : () => openPage<void>(
                              context,
                              OperatorReportPage(subject: ReportedChat(chat)),
                            ),
                    ),
                  ),
                if (chat.blocked)
                  SectionRow(
                    key: const Key('info.unblock'),
                    title: texts.messagesUnblock,
                    opens: false,
                    onTap: loggedIn
                        ? () => unblockPeer(context, _chat, chat)
                        : null,
                  )
                else if (!chat.isUnchosen)
                  SectionRow(
                    key: const Key('info.block'),
                    title: texts.messagesBlock,
                    danger: loggedIn,
                    onTap: loggedIn
                        ? () => blockPeer(context, _chat, chat)
                        : null,
                  ),
                SectionRow(
                  key: const Key('info.delete'),
                  title: chat.state == ChatState.requested
                      ? texts.messagesWithdraw
                      : texts.messagesDelete,
                  danger: loggedIn,
                  onTap: loggedIn ? () => _onDelete(chat) : null,
                ),
              ],
            ),
            ActionError(action: _chat, describe: chatErrorText),
          ],
        ),
      ],
    );
  }

  Widget _delivery(
    BuildContext context,
    ChatSummary chat,
    ChatSettings settings, {
    required bool loggedIn,
  }) {
    final texts = MessagesLocalizations.of(context);
    final chats = CoreScope.of(context).chats();
    String value(bool? own, {required bool on}) => switch (own) {
      true => texts.messagesOn,
      false => texts.messagesOff,
      null => on ? texts.messagesFollowsOn : texts.messagesFollowsOff,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        Section(
          title: texts.messagesDelivery,
          children: [
            SectionRow(
              key: const Key('info.neverServer'),
              title: texts.messagesNeverServer,
              value: value(settings.neverServer, on: settings.neverServerOn),
              subtitle: texts.messagesNeverServerText,
              onTap: loggedIn
                  ? () => _change(
                      title: texts.messagesNeverServer,
                      available: true,
                      set: (value) => chats.setNeverServer(
                        chatId: chat.chatId,
                        value: value,
                      ),
                    )
                  : null,
            ),
            SectionRow(
              key: const Key('info.hideIp'),
              title: texts.messagesHideIp,
              value: value(settings.hideIp, on: settings.hideIpOn),
              subtitle: settings.relayAvailable || settings.hideIpOn
                  ? texts.messagesHideIpText
                  : texts.messagesNoRelay,
              onTap: loggedIn
                  ? () => _change(
                      title: texts.messagesHideIp,
                      available: settings.relayAvailable,
                      set: (value) =>
                          chats.setHideIp(chatId: chat.chatId, value: value),
                    )
                  : null,
            ),
          ],
        ),
        if (settings.hideIpOn && !settings.relayAvailable)
          NoticeCard(tone: Tone.warning, text: texts.messagesHideIpStuck),
        ActionError(action: _settings, describe: chatErrorText),
      ],
    );
  }
}

enum _Choice { follow, on, off }
