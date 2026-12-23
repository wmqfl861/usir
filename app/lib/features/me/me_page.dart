// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import 'l10n/me_localizations.dart';

/// The Me tab: the account, the settings and the security. For now it
/// shows the session state the core library reports and the core
/// library's version.
class MePage extends StatelessWidget {
  const MePage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return UsirPage(
      title: texts.meTitle,
      children: [
        CoreValue(
          stream: (core) => core.sessionState(),
          builder: (context, session) => Section(
            children: [
              SectionRow(
                key: const Key('me.session'),
                leading: const Icon(Icons.account_circle_outlined),
                title: _describe(texts, session),
              ),
            ],
          ),
        ),
        Section(
          children: [
            SectionRow(
              key: const Key('me.coreVersion'),
              title: texts.meCoreVersion(CoreScope.of(context).coreVersion()),
            ),
          ],
        ),
      ],
    );
  }

  static String _describe(MeLocalizations texts, SessionState? state) {
    if (state == null) return texts.meSessionLoading;
    return switch (state.phase) {
      SessionPhase.signedOut => texts.meSignedOut,
      SessionPhase.signedIn => texts.meSignedIn(state.userId ?? ''),
      SessionPhase.takeoverPending => texts.meTakeoverPending,
      SessionPhase.readOnly => texts.meReadOnly,
      SessionPhase.archiveUnavailable => texts.meArchiveUnavailable,
    };
  }
}
