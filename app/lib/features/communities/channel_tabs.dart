// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// The channels of a community in one row, in the order that the owner gave
/// them. Those that do not fit scroll into view.
class ChannelTabs extends StatefulWidget {
  const ChannelTabs({
    super.key,
    required this.channels,
    required this.current,
    required this.muted,
    required this.onChoose,
  });

  /// The channels; at least one.
  final List<ChannelView> channels;

  /// The key of the one that shows.
  final String current;

  /// Whether the notifications of the community are off.
  final bool muted;

  /// Takes the key of the one that the user wants to see.
  final ValueChanged<String> onChoose;

  @override
  State<ChannelTabs> createState() => _ChannelTabsState();
}

class _ChannelTabsState extends State<ChannelTabs>
    with TickerProviderStateMixin {
  late TabController _tabs = _controller();

  int get _index =>
      widget.channels.indexWhere((channel) => channel.key == widget.current);

  TabController _controller() => TabController(
    length: widget.channels.length,
    initialIndex: _index,
    vsync: this,
  );

  @override
  void didUpdateWidget(ChannelTabs oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_tabs.length != widget.channels.length) {
      _tabs.dispose();
      _tabs = _controller();
    } else if (_tabs.index != _index) {
      _tabs.index = _index;
    }
  }

  @override
  void dispose() {
    _tabs.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final style = Theme.of(context).textTheme.titleSmall;
    return Material(
      color: colors.page,
      child: TabBar(
        // It has the chosen tab in sight when it opens, and does not see to
        // that later on: so another one opens when the phone turns or its
        // texts change their size.
        key: ValueKey((
          MediaQuery.sizeOf(context).width,
          MediaQuery.textScalerOf(context),
        )),
        controller: _tabs,
        isScrollable: true,
        tabAlignment: TabAlignment.start,
        padding: const EdgeInsets.symmetric(horizontal: Gaps.s),
        labelPadding: const EdgeInsets.symmetric(horizontal: Gaps.m),
        labelStyle: style,
        unselectedLabelStyle: style,
        labelColor: colors.accent,
        unselectedLabelColor: colors.muted,
        indicatorColor: colors.accent,
        dividerColor: colors.line,
        onTap: (index) => widget.onChoose(widget.channels[index].key),
        tabs: [
          for (final channel in widget.channels)
            _ChannelTab(
              key: Key('channel.${channel.key}'),
              channel: channel,
              muted: widget.muted,
            ),
        ],
      ),
    );
  }
}

/// The name of a channel, with a sign for what is special about it.
class _ChannelTab extends StatelessWidget implements PreferredSizeWidget {
  const _ChannelTab({super.key, required this.channel, required this.muted});

  final ChannelView channel;
  final bool muted;

  /// How wide a name may be, so that it leaves room for the others: about
  /// ten Chinese characters, and never the whole screen.
  static double _widest(BuildContext context) => math.min(
    10 * MediaQuery.textScalerOf(context).scale(16),
    0.7 * MediaQuery.sizeOf(context).width,
  );

  @override
  Size get preferredSize => const Size.fromHeight(minTapHeight);

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return ConstrainedBox(
      constraints: const BoxConstraints(
        minHeight: minTapHeight,
        minWidth: minTapHeight - 2 * Gaps.m,
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.xs,
        children: [
          if (channel.kind.icon case final icon?) Icon(icon, size: 18),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: _widest(context)),
            child: Text(
              channelName(context, channel.name),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          if (channel.access is ChannelAccess_Waiting)
            Icon(
              Icons.hourglass_empty,
              size: 16,
              semanticLabel: texts.communitiesNotIn,
            )
          else if (channel.unread > 0)
            CountBadge(
              count: channel.unread,
              quiet: muted,
              semanticLabel: texts.communitiesUnread(channel.unread),
            ),
        ],
      ),
    );
  }
}

/// How the app shows the kinds of channels.
extension ChannelKindSigns on ChannelKind {
  /// The sign beside the name; none for what most channels are.
  IconData? get icon => switch (this) {
    ChannelKind.announcement => Icons.campaign_outlined,
    ChannelKind.files => Icons.folder_outlined,
    ChannelKind.chat => null,
  };
}
