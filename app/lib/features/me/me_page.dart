// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../shell/core_scope.dart';
import 'l10n/me_localizations.dart';

/// The Me tab: the account, the settings and the security. For now it
/// shows the session state the core library reports and the core
/// library's version.
class MePage extends StatefulWidget {
  const MePage({super.key});

  @override
  State<MePage> createState() => _MePageState();
}

class _MePageState extends State<MePage> {
  UsirApp? _core;
  Stream<SessionState>? _session;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (!identical(core, _core)) {
      _core = core;
      // One subscription per core, not one per build.
      _session = core.sessionState();
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(texts.meTitle)),
      body: ListView(
        children: [
          StreamBuilder<SessionState>(
            stream: _session,
            builder: (context, snapshot) => ListTile(
              key: const Key('me.session'),
              leading: const Icon(Icons.account_circle_outlined),
              title: Text(_describe(texts, snapshot.data)),
            ),
          ),
          ListTile(
            key: const Key('me.coreVersion'),
            title: Text(texts.meCoreVersion(_core!.coreVersion())),
          ),
        ],
      ),
    );
  }

  static String _describe(MeLocalizations texts, SessionState? state) {
    if (state == null) return texts.meSessionLoading;
    return switch (state.phase) {
      SessionPhase.signedOut => texts.meSignedOut,
      SessionPhase.signedIn => texts.meSignedIn(state.userId ?? ''),
      SessionPhase.takeoverPending => texts.meTakeoverPending,
      SessionPhase.readOnly => texts.meReadOnly,
    };
  }
}
