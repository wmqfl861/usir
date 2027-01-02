// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/backup_first.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'account_and_backup_page.dart';
import 'l10n/security_localizations.dart';
import 'messages_here.dart';

/// Logs this phone out of the account, after saying what the user could
/// lose with that.
class LogOutPage extends StatefulWidget {
  const LogOutPage({super.key});

  @override
  State<LogOutPage> createState() => _LogOutPageState();
}

class _LogOutPageState extends State<LogOutPage> {
  final _logOut = UserAction();
  bool _keep = true;

  @override
  void dispose() {
    _logOut.dispose();
    super.dispose();
  }

  Future<void> _onLogOut(SecurityState state) async {
    final auth = CoreScope.of(context).auth();
    final keep = _keep;
    if (!await _isSure(state, keep: keep)) return;
    final isOut = await _logOut.run(() => auth.logOut(keepMessages: keep));
    // Without the messages the app begins anew, and has closed this page.
    if (!isOut || !mounted) return;
    toast(context, SecurityLocalizations.of(context).securityLoggedOut);
    backToTabsFrom(context);
  }

  /// Asks once more before something is gone that nothing brings back.
  Future<bool> _isSure(SecurityState state, {required bool keep}) async {
    final texts = SecurityLocalizations.of(context);
    final lost = state.keyIdentity ? texts.securityLogOutSureText : null;
    if (!keep) {
      return confirm(
        context,
        title: texts.securityLogOutDelete,
        text: [texts.securityLogOutDeleteText, ?lost].join('\n\n'),
        confirmLabel: texts.securityLogOutDeleteGo,
        danger: true,
      );
    }
    if (lost == null) return true;
    return confirm(
      context,
      title: texts.securityLogOutSure,
      text: lost,
      confirmLabel: texts.securityLogOutSureGo,
    );
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.security().securityState(),
    builder: (context, state) => ListenableBuilder(
      listenable: _logOut,
      builder: (context, _) {
        final texts = SecurityLocalizations.of(context);
        return StepPage(
          heading: texts.securityLogOut,
          intro: texts.securityLogOutText,
          actions: [
            UsirButton(
              key: const Key('logOut.go'),
              label: _keep
                  ? texts.securityLogOut
                  : texts.securityLogOutDeleteGo,
              danger: !_keep,
              busy: _logOut.running,
              onPressed: state == null ? null : () => _onLogOut(state),
            ),
          ],
          children: [
            ?_warning(texts, state),
            BackupFirst(
              text: (state?.keyIdentity ?? false)
                  ? BackupLocalizations.of(context).backupFirstLogOutKey
                  : BackupLocalizations.of(context).backupFirstLogOut,
            ),
            MessagesHere(
              keep: _keep,
              keepText: texts.securityMessagesKeepLogOut,
              onChanged: _logOut.running
                  ? null
                  : (keep) => setState(() => _keep = keep),
            ),
            ActionError(action: _logOut),
          ],
        );
      },
    ),
  );

  /// What the user should look after before they log out, if anything.
  Widget? _warning(SecurityLocalizations texts, SecurityState? state) {
    final (title, text, action) = switch (state) {
      SecurityState(keyIdentity: true) => (
        texts.securityLogOutKeyLeaves,
        texts.securityLogOutKeyLeavesText,
        texts.securityLogOutCheck,
      ),
      SecurityState(recovery: RecoveryState.missing) => (
        texts.securityRecoveryMissing,
        texts.securityLogOutNoRecovery,
        texts.securityRecoverySetUp,
      ),
      _ => (null, null, null),
    };
    if (text == null || action == null) return null;
    return NoticeCard(
      tone: Tone.warning,
      title: title,
      text: text,
      actions: [
        UsirButton(
          key: const Key('logOut.first'),
          label: action,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: () =>
              openPage<void>(context, const AccountAndBackupPage()),
        ),
      ],
    );
  }
}
