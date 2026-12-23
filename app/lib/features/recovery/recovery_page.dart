// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'l10n/recovery_localizations.dart';
import 'set_recovery_page.dart';

/// Leads the user of a new account to a recovery key or password, and says
/// what happens without one. A key identity needs neither: its 12 words or
/// its key file do the same.
class RecoveryPage extends StatelessWidget {
  const RecoveryPage({super.key, required this.onDone});

  /// Goes on to the app, with a recovery key or password, or without one
  /// when the user leaves that for later.
  final VoidCallback onDone;

  Future<void> _open(BuildContext context, Widget page, String done) async {
    final isSet = await openPage<bool>(context, page);
    if (isSet != true || !context.mounted) return;
    toast(context, done);
    onDone();
  }

  Future<void> _onLater(BuildContext context) async {
    final texts = RecoveryLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.recoveryLaterTitle,
      text: texts.recoveryLaterText,
      confirmLabel: texts.recoveryLater,
    );
    if (sure && context.mounted) onDone();
  }

  @override
  Widget build(BuildContext context) {
    final texts = RecoveryLocalizations.of(context);
    return StepPage(
      heading: texts.recoveryHeading,
      intro: texts.recoveryIntro,
      actions: [
        UsirButton(
          key: const Key('recovery.makeKey'),
          label: texts.recoveryMakeKey,
          onPressed: () =>
              _open(context, const RecoveryKeyPage(), texts.recoveryKeySet),
        ),
        UsirButton(
          key: const Key('recovery.ownPassword'),
          label: texts.recoveryOwnPassword,
          rank: ButtonRank.secondary,
          onPressed: () => _open(
            context,
            const RecoveryPasswordPage(),
            texts.recoveryPasswordSet,
          ),
        ),
        UsirButton(
          key: const Key('recovery.later'),
          label: texts.recoveryLater,
          rank: ButtonRank.plain,
          onPressed: () => _onLater(context),
        ),
      ],
      children: [
        NoticeCard(
          tone: Tone.warning,
          title: texts.recoveryWarningTitle,
          text: texts.recoveryWarning,
        ),
      ],
    );
  }
}
