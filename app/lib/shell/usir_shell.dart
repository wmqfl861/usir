// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../features/communities/communities_page.dart';
import '../features/communities/l10n/communities_localizations.dart';
import '../features/me/l10n/me_localizations.dart';
import '../features/me/me_page.dart';
import '../features/messages/l10n/messages_localizations.dart';
import '../features/messages/messages_page.dart';
import 'core_scope.dart';

/// The languages of the app; Chinese first.
const supportedLocales = [Locale('zh'), Locale('en')];

/// The app's frame around the three tabs. It tells the core library when
/// the app goes to the background and back.
class UsirShell extends StatefulWidget {
  const UsirShell({super.key, required this.core, this.locale});

  /// The core library, real or mock.
  final UsirApp core;

  /// The language; by default the device's.
  final Locale? locale;

  @override
  State<UsirShell> createState() => _UsirShellState();
}

class _UsirShellState extends State<UsirShell> {
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) => widget.core.setForeground(
        foreground: state == AppLifecycleState.resumed,
      ),
    );
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return CoreScope(
      core: widget.core,
      child: MaterialApp(
        title: 'U社',
        locale: widget.locale,
        supportedLocales: supportedLocales,
        localizationsDelegates: const [
          ...GlobalMaterialLocalizations.delegates,
          MessagesLocalizations.delegate,
          CommunitiesLocalizations.delegate,
          MeLocalizations.delegate,
        ],
        home: const HomeTabs(),
      ),
    );
  }
}

/// The three tabs at the bottom: Messages, Communities, Me.
class HomeTabs extends StatefulWidget {
  const HomeTabs({super.key});

  @override
  State<HomeTabs> createState() => _HomeTabsState();
}

class _HomeTabsState extends State<HomeTabs> {
  int _index = 0;

  @override
  Widget build(BuildContext context) {
    final messages = MessagesLocalizations.of(context);
    final communities = CommunitiesLocalizations.of(context);
    final me = MeLocalizations.of(context);
    return Scaffold(
      body: IndexedStack(
        index: _index,
        children: const [MessagesPage(), CommunitiesPage(), MePage()],
      ),
      bottomNavigationBar: NavigationBar(
        selectedIndex: _index,
        onDestinationSelected: (index) => setState(() => _index = index),
        destinations: [
          NavigationDestination(
            key: const Key('tab.messages'),
            icon: const Icon(Icons.chat_bubble_outline),
            selectedIcon: const Icon(Icons.chat_bubble),
            label: messages.messagesTab,
          ),
          NavigationDestination(
            key: const Key('tab.communities'),
            icon: const Icon(Icons.groups_outlined),
            selectedIcon: const Icon(Icons.groups),
            label: communities.communitiesTab,
          ),
          NavigationDestination(
            key: const Key('tab.me'),
            icon: const Icon(Icons.person_outline),
            selectedIcon: const Icon(Icons.person),
            label: me.meTab,
          ),
        ],
      ),
    );
  }
}
