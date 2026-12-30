// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/channel_tabs.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/find_field.dart';
import '../communities/l10n/communities_localizations.dart';
import '../conversation/conversation_host.dart';
import '../conversation/l10n/conversation_localizations.dart';
import 'chat_texts.dart';
import 'forward_to_page.dart';
import 'l10n/messages_localizations.dart';

/// Lets the user choose where the content of [message] goes on to, and sends
/// it: a [Forward] for every page with messages.
void forwardMessage(
  BuildContext context, {
  required MessageView message,
  required ShownMessages messages,
  required FileHost host,
}) => unawaited(
  openPage<void>(
    context,
    ForwardPage(what: (message: message, messages: messages, host: host)),
    modal: true,
  ),
);

/// Where the user chooses where a message goes that they forward: the private
/// chats in which they can write, the one with the latest activity first, and
/// the communities with such a channel. It closes once the message is gone.
class ForwardPage extends StatefulWidget {
  const ForwardPage({super.key, required this.what});

  /// The message.
  final ForwardedMessage what;

  @override
  State<ForwardPage> createState() => _ForwardPageState();
}

class _ForwardPageState extends State<ForwardPage> {
  final _find = TextEditingController();

  /// Whether the user wants to see all of the private chats.
  bool _all = false;

  /// How many private chats there are at first, so that the communities below
  /// them can be seen as well.
  static const _few = 5;

  @override
  void dispose() {
    _find.dispose();
    super.dispose();
  }

  /// What the user looks for is in one of [names].
  bool _fits(List<String?> names) {
    final words = FindField.words(_find);
    return words.isEmpty ||
        names.any((name) => name?.toLowerCase().contains(words) ?? false);
  }

  void _onChat(ChatSummary chat) =>
      _open(ForwardToPage(what: widget.what, place: ChatPlace(chat)));

  void _onCommunity(CommunityView community, List<ChannelView> channels) =>
      _open(
        channels.length == 1
            ? ForwardToPage(
                what: widget.what,
                place: ChannelPlace(community, channels.single),
              )
            : _ChannelsPage(
                what: widget.what,
                communityId: community.communityId,
              ),
      );

  Future<void> _open(Widget page) async {
    final gone = await openPage<bool>(context, page) ?? false;
    if (gone && mounted) closePageOf(context);
  }

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: ConversationLocalizations.of(context).conversationForward,
    body: CoreList<ChatSummary, ChatListDiff>(
      stream: (core) => core.chats().chatList(),
      apply: applyChatChange,
      builder: (context, chats) => CommunitiesValue(
        builder: (context, communities) {
          if (chats == null || communities == null) return const PageLoading();
          return _places(
            context,
            [
              for (final chat in chats)
                if (chat.state == ChatState.active && !chat.blocked) chat,
            ],
            [
              for (final community in communities)
                if (_channelsFor(community, widget.what) case final channels
                    when channels.isNotEmpty)
                  (community, channels),
            ],
          );
        },
      ),
    ),
  );

  Widget _places(
    BuildContext context,
    List<ChatSummary> chats,
    List<(CommunityView, List<ChannelView>)> communities,
  ) {
    final texts = MessagesLocalizations.of(context);
    if (chats.isEmpty && communities.isEmpty) {
      return PagePlaceholder(
        icon: Icons.shortcut,
        title: texts.messagesForwardNowhere,
        text: texts.messagesForwardNowhereText,
      );
    }
    return ContentWidth(
      child: ListenableBuilder(
        listenable: _find,
        builder: (context, _) => _list(
          context,
          [
            for (final chat in chats)
              if (_fits([chat.peerName, chat.peerUserId])) chat,
          ],
          [
            for (final (community, channels) in communities)
              if (_fits([community.name])) (community, channels),
          ],
        ),
      ),
    );
  }

  Widget _list(
    BuildContext context,
    List<ChatSummary> chats,
    List<(CommunityView, List<ChannelView>)> communities,
  ) {
    final texts = MessagesLocalizations.of(context);
    final nothing = chats.isEmpty && communities.isEmpty;
    // One more takes no more room than the row that shows them all.
    final cut =
        !_all && FindField.words(_find).isEmpty && chats.length > _few + 1;
    return CustomScrollView(
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      slivers: [
        SliverFindField(
          field: FindField(
            name: 'forward',
            controller: _find,
            hint: texts.messagesForwardFind,
          ),
        ),
        if (nothing)
          SliverFillRemaining(
            hasScrollBody: false,
            child: PagePlaceholder(
              icon: Icons.search_off,
              title: texts.messagesForwardNotFound,
            ),
          ),
        if (chats.isNotEmpty) ...[
          SliverToBoxAdapter(
            child: ListHeading(text: texts.messagesForwardChats),
          ),
          SliverList.separated(
            itemCount: cut ? _few + 1 : chats.length,
            itemBuilder: (context, index) => cut && index == _few
                ? ListRow(
                    key: const Key('forward.all'),
                    leading: const RowIcon(icon: Icons.expand_more),
                    title: texts.messagesForwardAllChats(chats.length),
                    onTap: () => setState(() => _all = true),
                  )
                : _ChatRow(
                    chat: chats[index],
                    onTap: () => _onChat(chats[index]),
                  ),
            separatorBuilder: (context, index) => const ListRowDivider(),
          ),
        ],
        if (communities.isNotEmpty) ...[
          SliverToBoxAdapter(
            child: ListHeading(
              text: CommunitiesLocalizations.of(context).communitiesTitle,
            ),
          ),
          SliverList.separated(
            itemCount: communities.length,
            itemBuilder: (context, index) {
              final (community, channels) = communities[index];
              return _CommunityRow(
                community: community,
                channels: channels,
                onTap: () => _onCommunity(community, channels),
              );
            },
            separatorBuilder: (context, index) => const ListRowDivider(),
          ),
        ],
        if (!nothing)
          SliverPadding(
            padding: EdgeInsets.only(
              bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
            ),
          ),
      ],
    );
  }
}

/// The channels of [community] into which the user can forward a message,
/// also while they are muted: the next page says so. Group files are files
/// and pictures.
List<ChannelView> _channelsFor(CommunityView community, ForwardedMessage what) {
  if (community.state is! CommunityState_Member) return const [];
  final may = community.actions.contains;
  return [
    for (final channel in community.channels)
      if (channel.access is ChannelAccess_Joined &&
          switch (channel.kind) {
            ChannelKind.chat => true,
            ChannelKind.announcement => may(CommunityAction.postAnnouncement),
            ChannelKind.files =>
              may(CommunityAction.uploadFile) &&
                  switch (what.message.content) {
                    MessageContent_File() || MessageContent_Image() => true,
                    _ => false,
                  },
          })
        channel,
  ];
}

/// A private chat to choose. Names can be alike, so it says which account
/// that is.
class _ChatRow extends StatelessWidget {
  _ChatRow({required this.chat, required this.onTap})
    : super(key: Key('forward.chat.${chat.chatId}'));

  final ChatSummary chat;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ListRow(
    leading: ChatAvatar(chat: chat, size: ListRow.leadingSize),
    title: chatName(context, chat),
    line: switch (accountBelowName(chat)) {
      null => null,
      final account => TextSpan(text: account),
    },
    below: [
      if (chat.alerts.firstOrNull case final alert?)
        Text(
          alert.title(context),
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: alert.tone.ink(UsirColors.of(context))),
        ),
    ],
    onTap: onTap,
  );
}

/// A community to choose, and who can read what is in it. Where there is more
/// than one channel to choose from, another page has them.
class _CommunityRow extends StatelessWidget {
  _CommunityRow({
    required this.community,
    required this.channels,
    required this.onTap,
  }) : super(key: Key('forward.community.${community.communityId}'));

  final CommunityView community;
  final List<ChannelView> channels;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ListRow(
    leading: CommunityAvatar.of(community, size: ListRow.leadingSize),
    title: communityName(context, community.name),
    below: [if (community.joinMode case final mode?) JoinModeLine(mode: mode)],
    trailing: channels.length == 1
        ? null
        : Icon(Icons.chevron_right, color: UsirColors.of(context).outline),
    onTap: onTap,
  );
}

/// Where the user chooses the channel of a community.
class _ChannelsPage extends StatelessWidget {
  const _ChannelsPage({required this.what, required this.communityId});

  final ForwardedMessage what;
  final String communityId;

  Future<void> _onChannel(
    BuildContext context,
    CommunityView community,
    ChannelView channel,
  ) async {
    final gone = await openPage<bool>(
      context,
      ForwardToPage(what: what, place: ChannelPlace(community, channel)),
    );
    if ((gone ?? false) && context.mounted) closePageOf(context, true);
  }

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final channels = _channelsFor(community, what);
      return UsirPage.custom(
        title: communityName(context, community.name),
        subtitle: switch (community.joinMode) {
          null => null,
          final mode => JoinModeLine(mode: mode, inherits: true),
        },
        body: channels.isEmpty
            ? PagePlaceholder(
                icon: Icons.shortcut,
                title: MessagesLocalizations.of(context).messagesForwardNowhere,
              )
            : ContentWidth(
                child: ListView.separated(
                  padding: EdgeInsets.only(
                    top: Gaps.s,
                    bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
                  ),
                  itemCount: channels.length,
                  itemBuilder: (context, index) {
                    final channel = channels[index];
                    return ListRow(
                      key: Key('forward.channel.${channel.key}'),
                      leading: RowIcon(
                        icon: channel.kind.icon ?? Icons.forum_outlined,
                      ),
                      title: channelName(context, channel.name),
                      onTap: () =>
                          unawaited(_onChannel(context, community, channel)),
                    );
                  },
                  separatorBuilder: (context, index) => const ListRowDivider(),
                ),
              ),
      );
    },
  );
}
