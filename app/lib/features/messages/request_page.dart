// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../reports/l10n/reports_localizations.dart';
import '../reports/operator_report_page.dart';
import '../reports/operator_subject.dart';
import 'chat_actions.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';
import 'private_chat_page.dart';
import 'verify_in_person_page.dart';

/// Somebody asks for a private chat: who, their note, and the answer. Before
/// the user accepts, the page says that the other phone may see this one's
/// IP address, and offers to hide it.
class RequestPage extends StatefulWidget {
  const RequestPage({super.key, required this.chatId});

  /// The chat that the request started.
  final String chatId;

  @override
  State<RequestPage> createState() => _RequestPageState();
}

class _RequestPageState extends State<RequestPage> {
  final _accept = UserAction();
  final _decline = UserAction();
  final _block = UserAction();
  late final _actions = [_accept, _decline, _block];

  /// Whether the user turned the switch on. The default of all chats may
  /// have it on already.
  bool? _hideIp;

  /// The request as the user answered it: it leaves the list, or becomes a
  /// chat, a moment before the page closes.
  ChatSummary? _answered;

  @override
  void dispose() {
    for (final action in _actions) {
      action.dispose();
    }
    super.dispose();
  }

  void _start(ChatSummary chat) {
    for (final action in _actions) {
      action.clear();
    }
    setState(() => _answered = chat);
  }

  /// Accepts [chat]. [hideIp] is what the switch shows, and [hiddenByDefault]
  /// whether the user's default has it on.
  Future<void> _onAccept(
    ChatSummary chat, {
    required bool hideIp,
    required bool hiddenByDefault,
  }) async {
    _start(chat);
    final chats = CoreScope.of(context).chats();
    final accepted = await _accept.run(() async {
      // Accepting can only turn it on, so against the default it is turned
      // off first.
      if (hiddenByDefault && !hideIp) {
        await chats.setHideIp(chatId: chat.chatId, value: false);
      }
      await chats.acceptRequest(chatId: chat.chatId, hideIp: hideIp);
    });
    if (!mounted) return;
    if (accepted) {
      replacePageOf(context, PrivateChatPage(chatId: chat.chatId));
    } else {
      setState(() => _answered = null);
    }
  }

  Future<void> _onDecline(ChatSummary chat) async {
    _start(chat);
    final declined = await _decline.run(
      () => CoreScope.of(context).chats().declineRequest(chatId: chat.chatId),
    );
    if (!mounted) return;
    if (declined) {
      toast(context, MessagesLocalizations.of(context).messagesDeclinedToast);
      closePageOf<void>(context);
    } else {
      setState(() => _answered = null);
    }
  }

  Future<void> _onBlock(ChatSummary chat) async {
    _start(chat);
    final blocked = await blockPeer(
      context,
      _block,
      chat,
      // The request goes with it, and with that the way to report it.
      also: MessagesLocalizations.of(context).messagesBlockRequestText,
    );
    if (!mounted) return;
    if (blocked) {
      closePageOf<void>(context);
    } else {
      setState(() => _answered = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return ChatValue(
      chatId: widget.chatId,
      builder: (context, chat, {required loaded}) {
        final request =
            _answered ?? (chat?.state == ChatState.incoming ? chat : null);
        if (request != null) return _request(context, request);
        return UsirPage.custom(
          title: texts.messagesRequestTitle,
          body: loaded
              ? PagePlaceholder(
                  icon: Icons.person_off_outlined,
                  title: texts.messagesRequestGone,
                  text: texts.messagesRequestGoneText,
                )
              : const PageLoading(),
        );
      },
    );
  }

  Widget _request(BuildContext context, ChatSummary chat) => ReadOnlyValue(
    builder: (context, readOnly) => CoreValue(
      arguments: [chat.chatId],
      stream: (core) => core.chats().chatSettings(chatId: chat.chatId),
      builder: (context, settings) {
        final texts = MessagesLocalizations.of(context);
        // Until the settings are there, as if there were a relay: accepting
        // says so when there is none.
        final relay = settings?.relayAvailable ?? true;
        final hiddenByDefault = relay && (settings?.hideIpOn ?? false);
        final hideIp = relay && (_hideIp ?? hiddenByDefault);
        return UsirPage(
          title: texts.messagesRequestTitle,
          banner: const AccountBanner(),
          children: [
            _Requester(chat: chat),
            _Note(note: chat.request?.note),
            Column(
              spacing: Gaps.m,
              children: [
                NoticeCard(
                  tone: hideIp ? Tone.success : Tone.info,
                  title: hideIp
                      ? texts.messagesIpHiddenTitle
                      : texts.messagesIpTitle,
                  text: hideIp
                      ? texts.messagesIpHiddenText
                      : texts.messagesIpText,
                ),
                Section(
                  children: [
                    SwitchRow(
                      key: const Key('request.hideIp'),
                      title: texts.messagesHideIpForPeer,
                      subtitle: relay
                          ? texts.messagesHideIpForPeerText
                          : texts.messagesNoRelay,
                      value: hideIp,
                      onChanged: relay && !readOnly
                          ? (value) => setState(() => _hideIp = value)
                          : null,
                    ),
                  ],
                ),
              ],
            ),
            ListenableBuilder(
              listenable: Listenable.merge(_actions),
              builder: (context, _) {
                final busy = _actions.any((action) => action.running);
                final free = !readOnly && !busy;
                return Column(
                  spacing: Gaps.s,
                  children: [
                    for (final action in _actions)
                      if (action.error case final error?)
                        ErrorNotice(
                          error: error,
                          text: chatErrorText(context, error),
                          actions: [
                            if (error.code == ChatErrorCodes.identityRefused)
                              VerifyButton(
                                contact: ContactRef.chat(chatId: chat.chatId),
                                name: chat.peerName,
                                userId: chat.peerUserId,
                                onVerified: action.clear,
                              ),
                          ],
                        ),
                    UsirButton(
                      key: const Key('request.accept'),
                      label: texts.messagesAccept,
                      busy: _accept.running,
                      onPressed: free
                          ? () => _onAccept(
                              chat,
                              hideIp: hideIp,
                              hiddenByDefault: hiddenByDefault,
                            )
                          : null,
                    ),
                    // To refuse takes no more than a login.
                    LoggedInValue(
                      builder: (context, loggedIn) => UsirButton(
                        key: const Key('request.decline'),
                        label: texts.messagesDecline,
                        rank: ButtonRank.secondary,
                        busy: _decline.running,
                        onPressed: loggedIn && !busy
                            ? () => _onDecline(chat)
                            : null,
                      ),
                    ),
                    LoggedInValue(
                      builder: (context, loggedIn) => UsirButton(
                        key: const Key('request.block'),
                        label: texts.messagesBlock,
                        rank: ButtonRank.plain,
                        danger: true,
                        busy: _block.running,
                        onPressed: loggedIn && !busy
                            ? () => _onBlock(chat)
                            : null,
                      ),
                    ),
                    UsirButton(
                      key: const Key('request.report'),
                      label: ReportsLocalizations.of(context).reportsReport,
                      rank: ButtonRank.plain,
                      onPressed: free
                          ? () => openPage<void>(
                              context,
                              OperatorReportPage(subject: ReportedChat(chat)),
                            )
                          : null,
                    ),
                  ],
                );
              },
            ),
          ],
        );
      },
    ),
  );
}

/// Who asks: their name, and the account or the community that they come
/// from. A request through a member list shows no account.
class _Requester extends StatelessWidget {
  const _Requester({required this.chat});

  final ChatSummary chat;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final community = chat.request?.sourceCommunityId;
    final name = chatName(context, chat);
    Widget header(String? line) => ProfileHeader(
      avatar: ChatAvatar(chat: chat, size: ProfileHeader.avatarSize),
      name: name,
      line: line,
    );
    if (community == null) {
      final account = chat.peerUserId;
      return header(account == name ? null : account);
    }
    return CommunityNameValue(
      communityId: community,
      builder: (context, name) => header(
        name == null
            ? texts.messagesRequestSourceUnknown
            : texts.messagesRequestSource(name),
      ),
    );
  }
}

/// The note as it is, plain text: addresses in it do not become links.
class _Note extends StatelessWidget {
  const _Note({required this.note});

  final String? note;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final note = this.note?.trim() ?? '';
    return Section(
      title: texts.messagesNote,
      children: [
        Padding(
          padding: const EdgeInsets.all(Gaps.l),
          child: Text(
            note.isEmpty ? texts.messagesNoNote : note,
            style: Theme.of(context).textTheme.bodyLarge!.copyWith(
              color: note.isEmpty ? UsirColors.of(context).muted : null,
            ),
          ),
        ),
      ],
    );
  }
}
