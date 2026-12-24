// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../features/communities/communities_page.dart';
import '../features/communities/l10n/communities_localizations.dart';
import '../features/me/l10n/me_localizations.dart';
import '../features/me/me_page.dart';
import '../features/me/new_announcements.dart';
import '../features/messages/l10n/messages_localizations.dart';
import '../features/messages/messages_page.dart';
import 'follow_link.dart';
import 'phone_notices.dart';

/// The three tabs at the bottom: Messages, Communities, Me. A tab is built
/// when it is opened for the first time and keeps its state from then on.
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
        child: NavigationBar(
          selectedIndex: _index,
          onDestinationSelected: _open,
          destinations: [
            NavigationDestination(
              key: const Key('tab.messages'),
              icon: const Icon(Icons.chat_bubble_outline),
              selectedIcon: const Icon(Icons.chat_bubble),
              label: MessagesLocalizations.of(context).messagesTab,
            ),
            NavigationDestination(
              key: const Key('tab.communities'),
              icon: const Icon(Icons.groups_outlined),
              selectedIcon: const Icon(Icons.groups),
              label: CommunitiesLocalizations.of(context).communitiesTab,
            ),
            NavigationDestination(
              key: const Key('tab.me'),
              icon: const Icon(Icons.person_outline),
              selectedIcon: const Icon(Icons.person),
              label: MeLocalizations.of(context).meTab,
            ),
          ],
        ),
      ),
    );
  }
}
