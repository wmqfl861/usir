// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import 'blocked_page.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';
import 'lookups.dart';
import 'nameless_note.dart';
import 'private_chat_page.dart';
import 'verify_in_person_page.dart';

/// Writes a request for a private chat to somebody: to an account, or to a
/// member of a community, whose account the app does not show.
class ComposeRequestPage extends StatefulWidget {
  const ComposeRequestPage({
    super.key,
    required this.target,
    this.userId,
    this.name,
    this.overTabs = false,
  });

  /// Whom to ask.
  final ChatTarget target;

  /// Their account, unless they are a member of a community who does not
  /// show it.
  final String? userId;

  /// Their name, when the app knows it.
  final String? name;

  /// Whether the new chat opens right above the tabs, and the pages that led
  /// here close. Otherwise it takes the place of this page alone.
  final bool overTabs;

  /// The longest note, in characters.
  static const maxNoteLength = 500;

  @override
  State<ComposeRequestPage> createState() => _ComposeRequestPageState();
}

class _ComposeRequestPageState extends State<ComposeRequestPage> {
  final _note = TextEditingController();
  final _send = UserAction();

  @override
  void dispose() {
    _note.dispose();
    _send.dispose();
    super.dispose();
  }

  /// Whom the request goes to, for verifying them.
  ContactRef get _contact => switch (widget.target) {
    ChatTarget_User(:final userId) => ContactRef.user(userId: userId),
    ChatTarget_Member(:final communityId, :final memberId) => ContactRef.member(
      communityId: communityId,
      memberId: memberId,
    ),
  };

  /// How long the note is, as the core library counts.
  int get _length => _note.text.trim().runes.length;

  /// Sends the request, or opens the chat that there is already among the
  /// ones in [known].
  Future<void> _onSend(Set<String> known) async {
    final texts = MessagesLocalizations.of(context);
    final core = CoreScope.of(context);
    final note = _note.text.trim();
    String? chatId;
    var needsConsent = false;

    // The core library says when a note needs the user's consent to go
    // through the servers, so the app need not know the settings.
    Future<bool> send({required bool consent}) => _send.run(() async {
      try {
        chatId = await core.chats().startChat(
          chat: NewChat(
            target: widget.target,
            note: note.isEmpty ? null : note,
            noteViaServerConfirmed: consent,
          ),
        );
      } on UsirError catch (error) {
        if (error.code != ChatErrorCodes.noteUnconfirmed) rethrow;
        needsConsent = true;
      }
    });

    if (!await send(consent: false)) return;
    if (needsConsent) {
      if (!mounted) return;
      final consent = await confirm(
        context,
        title: texts.messagesNoteServerTitle,
        text: texts.messagesNoteServerText,
        confirmLabel: texts.messagesNoteServerConfirm,
      );
      if (!consent || !await send(consent: true)) return;
    }
    final chat = chatId;
    if (chat == null || !mounted) return;
    // The page of the chat says itself that a request went out.
    if (known.contains(chat)) toast(context, texts.messagesAlreadyChatting);
    final page = PrivateChatPage(chatId: chat);
    if (widget.overTabs) {
      backToTabs(context);
      openPage<void>(context, page);
    } else {
      replacePage<void>(context, page);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return CoreList<ChatSummary, ChatListDiff>(
      stream: (core) => core.chats().chatList(),
      apply: applyChatChange,
      builder: (context, chats) => ReadOnlyValue(
        builder: (context, readOnly) => ListenableBuilder(
          listenable: Listenable.merge([_note, _send]),
          builder: (context, _) {
            final over = _length - ComposeRequestPage.maxNoteLength;
            return UsirPage(
              title: texts.messagesComposeTitle,
              banner: const AccountBanner(),
              children: [
                _Target(page: widget),
                Text(
                  texts.messagesComposeText,
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.bodyLarge,
                ),
                LabeledField(
                  label: texts.messagesNoteField,
                  field: (label) => TextField(
                    key: const Key('compose.note'),
                    controller: _note,
                    enabled: !readOnly,
                    minLines: 3,
                    maxLines: 8,
                    textCapitalization: TextCapitalization.sentences,
                    onChanged: (_) => _send.clear(),
                    decoration: InputDecoration(
                      label: label,
                      alignLabelWithHint: true,
                      helperText: texts.messagesNoteHelper,
                      errorText: over > 0
                          ? texts.messagesNoteTooLong(
                              ComposeRequestPage.maxNoteLength,
                              over,
                            )
                          : null,
                    ),
                  ),
                ),
                Column(
                  spacing: Gaps.s,
                  children: [
                    if (_send.error case final error?)
                      ErrorNotice(
                        error: error,
                        text: chatErrorText(context, error),
                        actions: [
                          if (error.code == ChatErrorCodes.peerBlocked)
                            UsirButton(
                              key: const Key('compose.blocked'),
                              label: texts.messagesBlockedTitle,
                              rank: ButtonRank.plain,
                              expand: false,
                              onPressed: () =>
                                  openPage<void>(context, const BlockedPage()),
                            )
                          else if (error.code == ChatErrorCodes.identityRefused)
                            VerifyButton(
                              contact: _contact,
                              name: widget.name,
                              userId: widget.userId,
                              onVerified: _send.clear,
                            ),
                        ],
                      ),
                    NamelessNote(
                      text: texts.messagesOwnNamelessText,
                      readOnly: readOnly || _send.running,
                      child: UsirButton(
                        key: const Key('compose.send'),
                        label: texts.messagesSendRequest,
                        busy: _send.running,
                        onPressed: over > 0 || readOnly
                            ? null
                            : () => _onSend({
                                for (final chat
                                    in chats ?? const <ChatSummary>[])
                                  chat.chatId,
                              }),
                      ),
                    ),
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// Whom the request goes to.
class _Target extends StatelessWidget {
  const _Target({required this.page});

  final ComposeRequestPage page;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final name = nameLine(page.name);
    ProfileHeader header({required String id, String? line}) => ProfileHeader(
      avatar: Avatar(id: id, name: name, size: ProfileHeader.avatarSize),
      name: name ?? page.userId ?? texts.messagesNameless,
      line: line,
    );
    return switch (page.target) {
      ChatTarget_User(:final userId) => header(
        id: userId,
        line: name == null ? null : userId,
      ),
      ChatTarget_Member(:final communityId, :final memberId) =>
        CommunityNameValue(
          communityId: communityId,
          builder: (context, community) => header(
            id: memberId,
            line: community == null
                ? texts.messagesRequestSourceUnknown
                : texts.messagesRequestSource(community),
          ),
        ),
    };
  }
}
