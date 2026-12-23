// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// Instead of the app when the message history on this phone cannot be
/// opened: why, and what is left to do. An app that went on without it would
/// look as if there were no messages.
class ArchiveUnavailablePage extends StatefulWidget {
  const ArchiveUnavailablePage({super.key, required this.reason});

  /// Why it cannot be opened.
  final SessionReason? reason;

  @override
  State<ArchiveUnavailablePage> createState() => _ArchiveUnavailablePageState();
}

class _ArchiveUnavailablePageState extends State<ArchiveUnavailablePage> {
  final _startOver = UserAction();

  @override
  void dispose() {
    _startOver.dispose();
    super.dispose();
  }

  Future<void> _onStartOver() async {
    final texts = AccountLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    final sure = await confirm(
      context,
      title: texts.accountArchiveStartOverTitle,
      text:
          '${texts.accountArchiveStartOverHint}\n\n'
          '${texts.accountArchiveStartOverKey}',
      confirmLabel: texts.accountArchiveStartOver,
      danger: true,
    );
    if (sure) await _startOver.run(() => auth.logOut(keepMessages: false));
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final reason = widget.reason;
    // Only a newer app can open the history of a newer app, and deleting it
    // would lose what an update brings back.
    final canStartOver = reason != SessionReason.archiveTooNew;
    return ListenableBuilder(
      listenable: _startOver,
      builder: (context, _) => StepPage(
        heading: texts.accountArchiveHeading,
        intro: switch (reason) {
          SessionReason.archiveKeyMissing => texts.accountArchiveKeyMissing,
          SessionReason.archiveTooNew => texts.accountArchiveTooNew,
          _ => texts.accountArchiveDamaged,
        },
        actions: [
          if (canStartOver)
            UsirButton(
              key: const Key('archive.startOver'),
              label: texts.accountArchiveStartOver,
              danger: true,
              busy: _startOver.running,
              onPressed: _onStartOver,
            ),
        ],
        children: [
          if (canStartOver) NoticeCard(text: texts.accountArchiveStartOverHint),
          ActionError(action: _startOver),
        ],
      ),
    );
  }
}
