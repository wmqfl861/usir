// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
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

  Future<void> _setUp(BuildContext context, _Secret secret) async {
    if (await _open(context, secret)) onDone();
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
          key: _Secret.key.buttonKey,
          label: texts.recoveryMakeKey,
          onPressed: () => _setUp(context, _Secret.key),
        ),
        UsirButton(
          key: _Secret.password.buttonKey,
          label: texts.recoveryOwnPassword,
          rank: ButtonRank.secondary,
          onPressed: () => _setUp(context, _Secret.password),
        ),
        UsirButton(
          key: const Key('recovery.later'),
          label: texts.recoveryLater,
          rank: ButtonRank.plain,
          onPressed: () => _onLater(context),
        ),
      ],
      children: const [_Warning()],
    );
  }
}

/// The same for an account that is in use: says what it has, and puts
/// another recovery key or password in the place of that. The user shows
/// first that the phone is theirs. Closes once it is done.
class ChangeRecoveryPage extends StatefulWidget {
  const ChangeRecoveryPage({
    super.key,
    required this.has,
    this.isReminder = false,
  });

  /// What the account has now.
  final RecoveryState has;

  /// Whether the app brings it up ([SecurityAlert.recoveryMissing]), and the
  /// user can put it off once more.
  final bool isReminder;

  @override
  State<ChangeRecoveryPage> createState() => _ChangeRecoveryPageState();
}

class _ChangeRecoveryPageState extends State<ChangeRecoveryPage> {
  final _later = UserAction();

  @override
  void dispose() {
    _later.dispose();
    super.dispose();
  }

  Future<void> _replace(_Secret secret, String label) async {
    if (!await confirmOwner(context, reason: label) || !mounted) return;
    if (await _open(context, secret) && mounted) closePageOf(context);
  }

  Future<void> _onLater() async {
    final security = CoreScope.of(context).security();
    final isGone = await _later.run(
      () => security.dismissAlert(alert: SecurityAlert.recoveryMissing),
    );
    if (isGone && mounted) closePageOf(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = RecoveryLocalizations.of(context);
    // What it has comes first, then the other one.
    final (heading, first, second) = switch (widget.has) {
      RecoveryState.key => (
        texts.recoveryHaveKey,
        (_Secret.key, texts.recoveryAnotherKey),
        (_Secret.password, texts.recoveryOwnPassword),
      ),
      RecoveryState.password => (
        texts.recoveryHavePassword,
        (_Secret.password, texts.recoveryAnotherPassword),
        (_Secret.key, texts.recoveryToKey),
      ),
      RecoveryState.missing ||
      RecoveryState.unknown ||
      RecoveryState.identityBackup => (
        null,
        (_Secret.key, texts.recoveryMakeKey),
        (_Secret.password, texts.recoveryOwnPassword),
      ),
    };
    Widget button((_Secret, String) way, ButtonRank rank) {
      final (secret, label) = way;
      return UsirButton(
        key: secret.buttonKey,
        label: label,
        rank: rank,
        onPressed: () => _replace(secret, label),
      );
    }

    return ListenableBuilder(
      listenable: _later,
      builder: (context, _) => StepPage(
        heading: heading ?? texts.recoveryHeading,
        intro: heading == null ? texts.recoveryIntro : texts.recoveryHaveIntro,
        actions: [
          button(first, ButtonRank.primary),
          button(second, ButtonRank.secondary),
          if (widget.isReminder)
            UsirButton(
              key: const Key('recovery.later'),
              label: texts.recoveryLater,
              rank: ButtonRank.plain,
              busy: _later.running,
              onPressed: _onLater,
            ),
        ],
        children: [
          if (heading == null)
            const _Warning()
          else
            NoticeCard(text: texts.recoveryReplace),
          if (_later.error case final error?) ErrorNotice(error: error),
        ],
      ),
    );
  }
}

/// What brings the account's keys back on a new phone.
enum _Secret {
  key(Key('recovery.makeKey')),
  password(Key('recovery.ownPassword'));

  const _Secret(this.buttonKey);

  /// The key of the button that sets it up.
  final Key buttonKey;
}

/// Has the user set up [secret]; true once it counts.
Future<bool> _open(BuildContext context, _Secret secret) async {
  final texts = RecoveryLocalizations.of(context);
  final isSet = await openPage<bool>(context, switch (secret) {
    _Secret.key => const RecoveryKeyPage(),
    _Secret.password => const RecoveryPasswordPage(),
  });
  if (isSet != true || !context.mounted) return false;
  toast(context, switch (secret) {
    _Secret.key => texts.recoveryKeySet,
    _Secret.password => texts.recoveryPasswordSet,
  });
  return true;
}

/// What happens to an account that has neither.
class _Warning extends StatelessWidget {
  const _Warning();

  @override
  Widget build(BuildContext context) {
    final texts = RecoveryLocalizations.of(context);
    return NoticeCard(
      tone: Tone.warning,
      title: texts.recoveryWarningTitle,
      text: texts.recoveryWarning,
    );
  }
}
