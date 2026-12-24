// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../design/design.dart';
import '../features/communities/communities_page.dart';
import '../features/communities/communities_waiting.dart';
import '../features/communities/l10n/communities_localizations.dart';
import '../features/me/l10n/me_localizations.dart';
import '../features/me/me_page.dart';
import '../features/me/new_announcements.dart';
import '../features/messages/l10n/messages_localizations.dart';
import '../features/messages/messages_page.dart';
import '../features/messages/messages_waiting.dart';
import 'core_values.dart';
import 'follow_link.dart';
import 'phone_notices.dart';

/// The three tabs at the bottom: Messages, Communities, Me. A tab is built
/// when it is opened for the first time and keeps its state from then on.
/// The first two say at the bottom how much waits for the user there.
class HomeTabs extends StatefulWidget {
  const HomeTabs({super.key});

  @override
  State<HomeTabs> createState() => _HomeTabsState();
}

class _HomeTabsState extends State<HomeTabs> {
  static const _pages = [MessagesPage(), CommunitiesPage(), MePage()];

  int _index = 0;
  final Set<int> _opened = {0};

  void _open(int index) => setState(() {
    _index = index;
    _opened.add(index);
  });

  @override
  Widget build(BuildContext context) => FollowOpenedLinks(
    child: FollowTappedNotices(child: NewAnnouncements(child: _tabs(context))),
  );

  Widget _tabs(BuildContext context) {
    return Scaffold(
      body: IndexedStack(
        index: _index,
        children: [
          for (final (index, page) in _pages.indexed)
            _opened.contains(index) ? page : const SizedBox.shrink(),
        ],
      ),
      bottomNavigationBar: DecoratedBox(
        // The line between the page and the bar, inside the bar.
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          border: Border(
            top: BorderSide(color: Theme.of(context).dividerColor, width: 0),
          ),
        ),
        child: LoggedInValue(
          // Without a login nothing new comes, and what is there cannot be
          // marked as read any more: the numbers would never go.
          builder: (context, loggedIn) => loggedIn
              ? MessagesWaiting(
                  builder: (context, messages) => CommunitiesWaiting(
                    builder: (context, communities) =>
                        _bar(context, messages, communities),
                  ),
                )
              : _bar(context, 0, 0),
        ),
      ),
    );
  }

  /// The bar with how much waits on the first two pages.
  Widget _bar(BuildContext context, int messages, int communities) {
    final messagesTexts = MessagesLocalizations.of(context);
    final communitiesTexts = CommunitiesLocalizations.of(context);
    final messagesUnread = messagesTexts.messagesUnread(messages);
    final communitiesUnread = communitiesTexts.communitiesUnread(communities);
    return NavigationBar(
      selectedIndex: _index,
      onDestinationSelected: _open,
      destinations: [
        NavigationDestination(
          key: const Key('tab.messages'),
          icon: _TabIcon(Icons.chat_bubble_outline, messages, messagesUnread),
          selectedIcon: _TabIcon(Icons.chat_bubble, messages, messagesUnread),
          label: messagesTexts.messagesTab,
        ),
        NavigationDestination(
          key: const Key('tab.communities'),
          icon: _TabIcon(Icons.groups_outlined, communities, communitiesUnread),
          selectedIcon: _TabIcon(Icons.groups, communities, communitiesUnread),
          label: communitiesTexts.communitiesTab,
        ),
        NavigationDestination(
          key: const Key('tab.me'),
          icon: const Icon(Icons.person_outline),
          selectedIcon: const Icon(Icons.person),
          label: MeLocalizations.of(context).meTab,
        ),
      ],
    );
  }
}

/// The picture of a tab, with how much waits there at its upper corner.
class _TabIcon extends StatelessWidget {
  const _TabIcon(this.icon, this.count, this.semanticLabel);

  /// The picture.
  final IconData icon;

  /// How much waits; nothing shows for 0.
  final int count;

  /// What screen readers say instead of the bare number.
  final String semanticLabel;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    // The picture does not grow with the texts, so the number hardly does.
    return MediaQuery.withClampedTextScaling(
      maxScaleFactor: 1.3,
      child: Badge(
        isLabelVisible: count > 0,
        backgroundColor: colors.badge,
        textColor: colors.onBadge,
        label: Text(
          count > 99 ? '99+' : '$count',
          semanticsLabel: semanticLabel,
        ),
        child: Icon(icon),
      ),
    );
  }
}
