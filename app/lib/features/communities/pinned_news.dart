// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../conversation/l10n/conversation_localizations.dart';
import '../conversation/message_menu.dart';
import '../conversation/message_text.dart';
import '../conversation/message_texts.dart';
import '../conversation/text_page.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// The pinned announcements of a community in a line above the others: the
/// one that was pinned last, and how many there are.
class PinnedBar extends StatelessWidget {
  const PinnedBar({super.key, required this.pinned, required this.onOpen});

  /// The pinned ones, the one pinned last first; at least one.
  final List<MessageView> pinned;

  /// Shows all of them.
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final colors = UsirColors.of(context);
    final styles = Theme.of(context).textTheme;
    return Material(
      color: colors.surface,
      child: MergeSemantics(
        child: Semantics(
          button: true,
          child: InkWell(
            key: const Key('pinned.open'),
            onTap: onOpen,
            child: ContentWidth(
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: Gaps.l,
                  vertical: Gaps.s,
                ),
                child: Row(
                  spacing: Gaps.m,
                  children: [
                    Icon(Icons.push_pin_outlined, color: colors.accent),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Text(
                            pinned.length == 1
                                ? texts.communitiesPinned
                                : texts.communitiesPinnedCount(pinned.length),
                            style: styles.labelMedium!.copyWith(
                              color: colors.accent,
                            ),
                          ),
                          Text(
                            contentOnOneLine(context, pinned.first.content),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: styles.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Icon(Icons.chevron_right, color: colors.outline),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Whether the user may pin announcements in [community]. The account is
/// [readOnly] for example after it moved on to another phone.
bool mayPin(CommunityView community, {required bool readOnly}) =>
    !readOnly && community.actions.contains(CommunityAction.postAnnouncement);

/// Pins or unpins [message], for the menu of the announcements in [opened];
/// nothing for one that cannot be pinned. [pinned] are those that are.
List<MessageCommand> pinCommands(
  BuildContext context,
  Community opened,
  MessageView message, {
  required List<MessageView> pinned,
}) {
  final texts = CommunitiesLocalizations.of(context);
  final id = message.messageId;
  if (pinned.any((message) => message.messageId == id)) {
    return [
      MessageCommand(
        label: texts.communitiesUnpin,
        icon: Icons.push_pin,
        run: () => opened.unpinAnnouncement(messageId: id),
      ),
    ];
  }
  final sent = switch (message.sending) {
    SendState_Sending() ||
    SendState_Waiting() ||
    SendState_AsksForServer() ||
    SendState_Failed() => false,
    _ => true,
  };
  final readable = switch (message.content) {
    MessageContent_Text() ||
    MessageContent_Image() ||
    MessageContent_Voice() ||
    MessageContent_File() => true,
    _ => false,
  };
  return [
    if (sent && readable)
      MessageCommand(
        label: texts.communitiesPin,
        icon: Icons.push_pin_outlined,
        run: () => opened.pinAnnouncement(messageId: id),
      ),
  ];
}

/// The pinned announcements of a community, whole. It closes with the ID of
/// the one that the user wants to see among the others.
class PinnedPage extends StatefulWidget {
  const PinnedPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<PinnedPage> createState() => _PinnedPageState();
}

class _PinnedPageState extends State<PinnedPage> {
  final _unpin = UserAction();

  /// The one that [_unpin] is about.
  String? _about;

  @override
  void dispose() {
    _unpin.dispose();
    super.dispose();
  }

  void _onUnpin(Community opened, String messageId) {
    _about = messageId;
    unawaited(_unpin.run(() => opened.unpinAnnouncement(messageId: messageId)));
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: widget.communityId,
      builder: (context, community) =>
          _page(context, mayPin(community, readOnly: readOnly)),
    ),
  );

  Widget _page(BuildContext context, bool mayPin) {
    final texts = CommunitiesLocalizations.of(context);
    return UsirPage.custom(
      title: texts.communitiesPinned,
      banner: const AccountBanner(),
      body: OpenedCommunity(
        communityId: widget.communityId,
        builder: (context, opened) => CoreValue(
          stream: (_) => opened.pinnedAnnouncements(),
          arguments: [opened],
          builder: (context, pinned) => switch (pinned) {
            null => const PageLoading(),
            [] => PagePlaceholder(
              icon: Icons.push_pin_outlined,
              title: texts.communitiesPinnedNone,
            ),
            final pinned => ContentWidth(
              child: ListView.separated(
                padding: EdgeInsets.fromLTRB(
                  Gaps.l,
                  Gaps.s,
                  Gaps.l,
                  Gaps.xl + MediaQuery.paddingOf(context).bottom,
                ),
                itemCount: pinned.length,
                itemBuilder: (context, index) =>
                    _card(context, opened, pinned[index], mayPin: mayPin),
                separatorBuilder: (context, index) =>
                    const SizedBox(height: Gaps.l),
              ),
            ),
          },
        ),
      ),
    );
  }

  Widget _card(
    BuildContext context,
    Community opened,
    MessageView message, {
    required bool mayPin,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final styles = Theme.of(context).textTheme;
    final muted = UsirColors.of(context).muted;
    final id = message.messageId;
    return Section(
      key: Key('pinned.$id'),
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.m, Gaps.l, Gaps.xs),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.s,
            children: [
              Row(
                spacing: Gaps.s,
                children: [
                  Expanded(
                    child: Text(
                      message.outgoing
                          ? ConversationLocalizations.of(context).conversationMe
                          : memberName(context, message.sender?.name),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: styles.titleMedium,
                    ),
                  ),
                  Text(
                    listTime(
                      context,
                      DateTime.fromMillisecondsSinceEpoch(message.sentAtMs),
                    ),
                    style: styles.bodySmall!.copyWith(color: muted),
                  ),
                ],
              ),
              switch (message.content) {
                MessageContent_Text(:final text, :final mentions) =>
                  ShortenedText(
                    text: text,
                    mentions: mentions,
                    onWhole: () => openPage<void>(
                      context,
                      MessageTextPage(message: message),
                    ),
                  ),
                final content => Text(contentOnOneLine(context, content)),
              },
              ListenableBuilder(
                listenable: _unpin,
                builder: (context, _) {
                  final here = _about == id;
                  final error = _unpin.error;
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (here && error != null)
                        ErrorNotice(
                          error: error,
                          text: memberErrorText(context, error),
                        ),
                      Wrap(
                        alignment: WrapAlignment.end,
                        children: [
                          if (mayPin)
                            UsirButton(
                              key: Key('pinned.unpin.$id'),
                              label: texts.communitiesUnpin,
                              rank: ButtonRank.plain,
                              expand: false,
                              busy: here && _unpin.running,
                              onPressed: _unpin.running
                                  ? null
                                  : () => _onUnpin(opened, id),
                            ),
                          UsirButton(
                            key: Key('pinned.show.$id'),
                            label: texts.communitiesPinnedShow,
                            rank: ButtonRank.plain,
                            expand: false,
                            onPressed: () => closePage(context, id),
                          ),
                        ],
                      ),
                    ],
                  );
                },
              ),
            ],
          ),
        ),
      ],
    );
  }
}
