// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../communities/channel_tabs.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import 'admin_page.dart';
import 'changes.dart';
import 'channel_page.dart';
import 'l10n/community_admin_localizations.dart';

/// The channels of a community, for its owner: the order in which everybody
/// sees them, one more, and the way to rename or delete one.
class EditChannelsPage extends StatelessWidget {
  const EditChannelsPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => AdminPage.custom(
        community: community,
        title: CommunityAdminLocalizations.of(context).adminChannels,
        body: community.actions.contains(CommunityAction.manageChannels)
            ? CoreValue(
                stream: (core) => core.settings().server(),
                builder: (context, server) => _Channels(
                  community: community,
                  most: server?.limits.channels,
                  readOnly: readOnly,
                ),
              )
            : const NotAllowed(),
      ),
    ),
  );
}

class _Channels extends StatefulWidget {
  const _Channels({
    required this.community,
    required this.most,
    required this.readOnly,
  });

  final CommunityView community;

  /// How many there can be, if the server has said so.
  final int? most;

  final bool readOnly;

  @override
  State<_Channels> createState() => _ChannelsState();
}

class _ChannelsState extends State<_Channels> {
  final _move = UserAction();

  /// The moves that are not on their way yet.
  final _moves = <CommunityChange>[];

  /// The keys of the channels as the user has put them, until they are that
  /// way in the community or a move did not go through.
  List<String>? _wanted;

  static List<String> _keysOf(CommunityView community) => [
    for (final channel in community.channels) channel.key,
  ];

  List<ChannelView> get _shown {
    final channels = widget.community.channels;
    final byKey = {for (final channel in channels) channel.key: channel};
    final wanted = _wanted;
    // Another one may have come or gone meanwhile.
    return wanted == null ||
            wanted.length != byKey.length ||
            !wanted.every(byKey.containsKey)
        ? channels
        : [for (final key in wanted) byKey[key]!];
  }

  @override
  void didUpdateWidget(_Channels oldWidget) {
    super.didUpdateWidget(oldWidget);
    final now = _keysOf(widget.community);
    if (listEquals(now, _keysOf(oldWidget.community))) return;
    // Of several moves each brings a new order: only the last one counts.
    if (!_move.running || listEquals(now, _wanted)) _wanted = null;
    // What had to be confirmed is.
    _move.clear();
  }

  @override
  void dispose() {
    _move.dispose();
    super.dispose();
  }

  Future<void> _onMove(int from, int to) async {
    if (from == to) return;
    final keys = [for (final channel in _shown) channel.key];
    final key = keys.removeAt(from);
    keys.insert(to, key);
    setState(() => _wanted = keys);
    _moves.add(CommunityChange.moveChannel(key: key, position: to));
    // One after the other: the run that is on its way takes this one, too.
    if (_move.running) return;
    final core = CoreScope.of(context);
    final id = widget.community.communityId;
    final moved = await _move.run(() async {
      while (_moves.isNotEmpty) {
        await changeCommunity(core, id, _moves.removeAt(0));
      }
    });
    _moves.clear();
    if (!moved && mounted) setState(() => _wanted = null);
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final channels = _shown;
    final most = widget.most;
    final full = most != null && channels.length >= most;
    return ContentWidth(
      child: ReorderableListView.builder(
        padding: EdgeInsets.fromLTRB(
          Gaps.l,
          Gaps.s,
          Gaps.l,
          Gaps.xl + MediaQuery.paddingOf(context).bottom,
        ),
        buildDefaultDragHandles: false,
        header: Padding(
          padding: const EdgeInsets.only(bottom: Gaps.xl),
          child: ListenableBuilder(
            listenable: _move,
            builder: (context, _) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: Gaps.m,
              children: [
                NoticeCard(text: texts.adminChannelsText),
                if (_move.error != null)
                  ChangeOutcome(
                    community: widget.community,
                    parts: const {CommunityPart.channels},
                    action: _move,
                  ),
              ],
            ),
          ),
        ),
        footer: Padding(
          padding: const EdgeInsets.only(top: Gaps.xl),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.m,
            children: [
              if (full) NoticeCard(text: texts.adminLimitChannels(most)),
              UsirButton(
                key: const Key('channels.add'),
                label: texts.adminChannelAdd,
                icon: Icons.add,
                rank: ButtonRank.secondary,
                onPressed: widget.readOnly || full
                    ? null
                    : () => openPage<void>(
                        context,
                        AddChannelPage(
                          communityId: widget.community.communityId,
                        ),
                      ),
              ),
            ],
          ),
        ),
        itemCount: channels.length,
        itemBuilder: (context, index) => _ChannelRow(
          key: Key('edit.${channels[index].key}'),
          channel: channels[index],
          index: index,
          isLast: index == channels.length - 1,
          onTap: widget.readOnly
              ? null
              : () => openPage<void>(
                  context,
                  ChannelPage(
                    communityId: widget.community.communityId,
                    channel: channels[index],
                  ),
                ),
        ),
        onReorderItem: widget.readOnly ? (_, _) {} : _onMove,
      ),
    );
  }
}

/// One channel, with a handle to drag it by. It looks like a [SectionRow],
/// but for a screen reader it is one with what the list puts around it: the
/// actions that move it.
class _ChannelRow extends StatelessWidget {
  const _ChannelRow({
    super.key,
    required this.channel,
    required this.index,
    required this.isLast,
    required this.onTap,
  });

  final ChannelView channel;
  final int index;
  final bool isLast;

  /// Opens the page about it; without it nothing can be changed now.
  final VoidCallback? onTap;

  static const _height = 56.0;

  @override
  Widget build(BuildContext context) {
    const round = Radius.circular(Corners.large);
    final colors = UsirColors.of(context);
    return Material(
      color: colors.surface,
      borderRadius: BorderRadius.vertical(
        top: index == 0 ? round : Radius.zero,
        bottom: isLast ? round : Radius.zero,
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (index > 0) const Divider(indent: Gaps.l),
          Row(
            children: [
              Expanded(
                child: Semantics(
                  button: onTap != null,
                  child: InkWell(onTap: onTap, child: _name(context, colors)),
                ),
              ),
              if (onTap != null)
                ReorderableDragStartListener(
                  index: index,
                  child: SizedBox.square(
                    dimension: _height,
                    child: Icon(Icons.drag_handle, color: colors.muted),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _name(BuildContext context, UsirColors colors) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: _height),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: Gaps.l, vertical: Gaps.m),
      child: Row(
        spacing: Gaps.m,
        children: [
          Icon(channel.kind.icon ?? Icons.chat_bubble_outline),
          Expanded(
            child: Text(
              channelName(context, channel.name),
              style: Theme.of(context).textTheme.bodyLarge,
            ),
          ),
          if (onTap != null) Icon(Icons.chevron_right, color: colors.outline),
        ],
      ),
    ),
  );
}
