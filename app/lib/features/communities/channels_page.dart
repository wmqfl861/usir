// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../community_admin/closing_page.dart';
import '../conversation/conversation_host.dart';
import '../conversation/conversation_view.dart';
import '../conversation/mentioning.dart';
import '../conversation/message_menu.dart';
import '../messages/forward_page.dart';
import '../reports/report_page.dart';
import 'channel_tabs.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'deletion_page.dart';
import 'group_files_view.dart';
import 'l10n/communities_localizations.dart';
import 'member_page.dart';
import 'mention_page.dart';
import 'pinned_news.dart';
import 'profile_page.dart';

/// The channels of a community of the account, also of one that it is not in
/// any more: those show what is left on the phone.
class ChannelsPage extends StatelessWidget {
  const ChannelsPage({
    super.key,
    required this.communityId,
    this.channel,
    this.message,
  });

  /// The community.
  final String communityId;

  /// The key of the channel to open first.
  final String? channel;

  /// The message in [channel] at which it opens.
  final String? message;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    builder: (context, community) =>
        Channels(community: community, channel: channel, message: message),
  );
}

/// The page of a community from inside: one channel at a time, and above it
/// the way to the others.
class Channels extends StatefulWidget {
  const Channels({
    super.key,
    required this.community,
    this.channel,
    this.message,
  });

  /// The community.
  final CommunityView community;

  /// The key of the channel to open first; otherwise it is the first one to
  /// chat in.
  final String? channel;

  /// The message in [channel] at which it opens, once; otherwise it is the
  /// first one that the user has not read.
  final String? message;

  @override
  State<Channels> createState() => _ChannelsState();
}

class _ChannelsState extends State<Channels> {
  late String? _key = _known(widget.channel) ?? _first;
  late String? _message = _key == widget.channel ? widget.message : null;

  List<ChannelView> get _channels => widget.community.channels;

  /// [key], if there is such a channel.
  String? _known(String? key) =>
      _channels.any((channel) => channel.key == key) ? key : null;

  String? get _first {
    final chats = _channels.where((c) => c.kind == ChannelKind.chat);
    final open = chats.where((c) => c.access is ChannelAccess_Joined);
    return (open.firstOrNull ?? chats.firstOrNull ?? _channels.firstOrNull)
        ?.key;
  }

  void _show(String? key) {
    _key = key;
    _message = null;
  }

  @override
  void didUpdateWidget(Channels oldWidget) {
    super.didUpdateWidget(oldWidget);
    final key = _key;
    if (key != null && _known(key) != null) return;
    _show(_first);
    // The owner deleted what the user looks at.
    final gone = oldWidget.community.channels
        .where((channel) => channel.key == key)
        .firstOrNull;
    if (gone == null) return;
    final texts = CommunitiesLocalizations.of(context);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      toast(
        context,
        texts.communitiesChannelGone(channelName(context, gone.name)),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final community = widget.community;
    final id = community.communityId;
    final current = _channels.where((c) => c.key == _key).firstOrNull;
    return UsirPage.custom(
      title: communityName(context, community.name),
      subtitle: switch (community.joinMode) {
        null => null,
        final mode => JoinModeLine(mode: mode, inherits: true),
      },
      actions: [
        if (community.state is CommunityState_Member)
          IconButton(
            key: const Key('channels.profile'),
            tooltip: texts.communitiesProfile,
            icon: const Icon(Icons.more_horiz),
            onPressed: () =>
                openPage<void>(context, CommunityProfilePage(communityId: id)),
          ),
      ],
      banner: _Warnings(community: community),
      body: current == null
          ? PagePlaceholder(
              icon: Icons.hourglass_empty,
              title: texts.communitiesNoChannels,
              text: texts.communitiesComingText,
            )
          : Column(
              children: [
                ChannelTabs(
                  channels: _channels,
                  current: current.key,
                  muted: community.mute?.muted ?? false,
                  onChoose: (key) => setState(() => _show(key)),
                ),
                Expanded(
                  child: _Channel(
                    // Every channel is a conversation of its own.
                    key: ValueKey(current.key),
                    community: community,
                    channel: current,
                    message: _message,
                  ),
                ),
              ],
            ),
    );
  }
}

/// What goes on with a community and its server, a line for each.
class _Warnings extends StatelessWidget {
  const _Warnings({required this.community});

  final CommunityView community;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return StatusBanners(
      children: [
        if (community.dissolvesAtMs case final dissolvesAtMs?)
          ClosingBanner(
            key: const Key('channels.closing'),
            dissolvesAtMs: dissolvesAtMs,
            onWhy: whyClosing(context, community),
          ),
        for (final (name, title, text) in [
          if (community.hints.any((h) => h is CommunityHint_ServerUnreachable))
            (
              'serverDown',
              texts.communitiesServerDown,
              texts.communitiesServerDownText,
            ),
          if (community.hints.any((h) => h is CommunityHint_ServiceDevice))
            (
              'serviceDevice',
              texts.communitiesServiceDevice,
              texts.communitiesServiceDeviceText,
            ),
          if (outsidersWarning(context, community) case final warning?)
            ('outsiders', warning.title, warning.text),
        ])
          StatusBanner(
            key: Key('channels.$name'),
            text: title,
            onTap: () => tell(context, title: title, text: text),
          ),
      ],
    );
  }
}

/// One channel: its messages, or what the user waits for before there are
/// any.
class _Channel extends StatelessWidget {
  const _Channel({
    super.key,
    required this.community,
    required this.channel,
    required this.message,
  });

  final CommunityView community;
  final ChannelView channel;

  /// The message at which it opens; `null` for the first unread one.
  final String? message;

  bool get _member => community.state is CommunityState_Member;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final room = channel.roomId;
    if (room == null) {
      return PagePlaceholder(
        icon: Icons.hourglass_empty,
        title: texts.communitiesChannelComing,
        text: texts.communitiesComingText,
      );
    }
    final wait = _member ? _waitText(context) : null;
    if (channel.kind == ChannelKind.files) {
      return GroupFilesView(community: community, channel: channel, wait: wait);
    }
    if (channel.kind != ChannelKind.announcement) {
      return _messages(context, room, wait);
    }
    return ReadOnlyValue(
      builder: (context, readOnly) => OpenedCommunity(
        communityId: community.communityId,
        builder: (context, opened) => CoreValue(
          stream: (_) => opened.pinnedAnnouncements(),
          arguments: [opened],
          builder: (context, pinned) => _messages(
            context,
            room,
            wait,
            above: (context, host) => pinned == null || pinned.isEmpty
                ? const SizedBox.shrink()
                : PinnedBar(
                    pinned: pinned,
                    onOpen: () => unawaited(_openPinned(context, host)),
                  ),
            commands: mayPin(community, readOnly: readOnly)
                ? (context, message) => pinCommands(
                    context,
                    opened,
                    message,
                    pinned: pinned ?? const [],
                  )
                : null,
          ),
        ),
      ),
    );
  }

  /// Shows all pinned announcements, and then the one that the user chose
  /// there among the others.
  Future<void> _openPinned(BuildContext context, ConversationHost host) async {
    final chosen = await openPage<String>(
      context,
      PinnedPage(communityId: community.communityId),
    );
    if (chosen != null && context.mounted) host.goTo(chosen);
  }

  Widget _messages(
    BuildContext context,
    String room,
    ({String title, String text})? wait, {
    Widget Function(BuildContext context, ConversationHost host)? above,
    List<MessageCommand> Function(BuildContext context, MessageView message)?
    commands,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final id = community.communityId;
    return ConversationView(
      id: room,
      open: (core) => withCommunity(
        core,
        id,
        (community) => community.openChannel(key: channel.key),
      ),
      start: switch (message) {
        null => const WindowStart.firstUnread(),
        final id => WindowStart.message(messageId: id),
      },
      describe: memberErrorText,
      showsSenders: true,
      above: above,
      commands: commands,
      onSender: _member
          ? (context, sender) => openPage<void>(
              context,
              MemberPage(
                communityId: id,
                memberId: sender.memberId,
                name: sender.name,
              ),
            )
          : null,
      whom: _member
          ? (context, {required everyone}) => openPage<Mentioned>(
              context,
              MentionPage(communityId: id, everyone: everyone),
            )
          : null,
      offersEveryone: channel.kind == ChannelKind.announcement,
      onForward: forwardMessage,
      onReport: (context, message) => reportMessage(
        context,
        community: community,
        channel: channel,
        message: message,
      ),
      onWhyDeleted: (context, {required conversation, required message}) =>
          openWhyDeleted(
            context,
            community: community,
            conversation: conversation,
            message: message,
          ),
      // A phone that was in the channel before still has its messages.
      empty: wait == null
          ? null
          : (context) =>
                PagePlaceholder(icon: Icons.hourglass_empty, title: wait.title),
      panel: (context, reason) => switch (reason) {
        NoSendReason_NotInChannel() when !_member => ClosedPanel(
          text: texts.communitiesKeptPanel,
        ),
        NoSendReason_NotInChannel() when wait != null => ClosedPanel(
          text: wait.text,
        ),
        _ => null,
      },
      hint: channel.kind == ChannelKind.announcement
          ? texts.communitiesWriteNews
          : null,
    );
  }

  /// What a member waits for before they are in the channel.
  ({String title, String text})? _waitText(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return switch (channel.access) {
      ChannelAccess_Joined() => null,
      ChannelAccess_Invited() || ChannelAccess_NotJoined() => (
        title: texts.communitiesEntering,
        text: texts.communitiesEnteringText,
      ),
      ChannelAccess_Waiting(wait: ChannelWait_Chat(:final fallbackAtMs)) => (
        title: texts.communitiesWaitingChat,
        text: texts.communitiesWaitingChatText(
          fullTime(context, DateTime.fromMillisecondsSinceEpoch(fallbackAtMs)),
        ),
      ),
      ChannelAccess_Waiting(wait: ChannelWait_ForAdmin()) =>
        channel.kind == ChannelKind.files
            ? (
                title: texts.communitiesWaitingFiles,
                text: texts.communitiesWaitingFilesText,
              )
            : (
                title: texts.communitiesWaitingNews,
                text: texts.communitiesWaitingNewsText,
              ),
    };
  }
}
