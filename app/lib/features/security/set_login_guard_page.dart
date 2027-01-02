// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../account/login_texts.dart';
import '../account/reauth.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';

/// Has the user set a login passphrase, or change the one that the account
/// has, after they have shown that this phone is theirs. True once the new
/// one counts, which logs out every other device.
Future<bool> setLoginGuard(
  BuildContext context, {
  required bool changes,
}) async {
  final texts = SecurityLocalizations.of(context);
  final isOwner = await confirmOwner(
    context,
    reason: changes
        ? texts.securityGuardChangeHeading
        : texts.securityGuardNewHeading,
  );
  if (!isOwner || !context.mounted) return false;
  final isSet = await openPage<bool>(
    context,
    SetLoginGuardPage(changes: changes),
  );
  return isSet ?? false;
}

/// Sets a login passphrase, or changes it, for which the user confirms with
/// a code that the account is theirs. Closes with true once it counts. Open
/// it with [setLoginGuard].
class SetLoginGuardPage extends StatefulWidget {
  const SetLoginGuardPage({super.key, required this.changes});

  /// Whether the account has one already.
  final bool changes;

  @override
  State<SetLoginGuardPage> createState() => _SetLoginGuardPageState();
}

class _SetLoginGuardPageState extends State<SetLoginGuardPage> {
  /// What the server asks for at least.
  static const _minLength = 8;

  final _typed = TextEditingController();
  final _again = TextEditingController();
  final _set = UserAction();

  @override
  void dispose() {
    _typed.dispose();
    _again.dispose();
    _set.dispose();
    super.dispose();
  }

  static bool _isWeak(UsirError? error) =>
      error?.code == LoginErrorCodes.guardWeak;

  Future<void> _go() async {
    final texts = SecurityLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    Reauth? reauth;
    final accepted = await _set.run(
      () async =>
          reauth = await auth.setLoginGuard(passphrase: _typed.text.trim()),
    );
    if (!accepted || !mounted) return;
    if (reauth case final reauth?) {
      final isSet = await verifyAgain(
        context,
        reauth: reauth,
        texts: ReauthTexts(
          heading: texts.securityGuardChangeHeading,
          intro: texts.securityGuardChangeText,
          action: texts.securityGuardChange,
          describe: (context, error) =>
              _isWeak(error) ? texts.securityGuardWeak : null,
        ),
      );
      if (!isSet || !mounted) return;
    }
    closePageOf(context, true);
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final backupTexts = BackupLocalizations.of(context);
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_typed, _again, _set]),
        builder: (context, _) {
          final typed = _typed.text.trim();
          final again = _again.text.trim();
          final error = _set.error;
          final isWeak = _isWeak(error);
          return PopScope(
            // Whoever leaves in between does not learn whether it counts.
            canPop: !_set.running,
            child: StepPage(
              heading: widget.changes
                  ? texts.securityGuardChangeHeading
                  : texts.securityGuardNewHeading,
              intro: texts.securityGuardNewIntro,
              actions: [
                UsirButton(
                  key: const Key('guard.go'),
                  label: widget.changes
                      ? CommonLocalizations.of(context).commonNext
                      : CommonLocalizations.of(context).commonDone,
                  busy: _set.running,
                  onPressed: typed.runes.length >= _minLength && again == typed
                      ? _go
                      : null,
                ),
              ],
              children: [
                SecretField(
                  key: const Key('guard.typed'),
                  controller: _typed,
                  label: texts.securityGuardNew,
                  helper: texts.securityGuardNewHint,
                  error: isWeak ? texts.securityGuardWeak : null,
                  enabled: !_set.running,
                  autofocus: true,
                  textInputAction: TextInputAction.next,
                  onChanged: (_) => _set.clear(),
                ),
                SecretField(
                  key: const Key('guard.again'),
                  controller: _again,
                  label: backupTexts.backupNewPasswordAgain,
                  error: typed.startsWith(again)
                      ? null
                      : backupTexts.backupNewPasswordDiffers,
                  enabled: !_set.running,
                  onChanged: (_) => _set.clear(),
                ),
                NoticeCard(text: texts.securityGuardOthers),
                if (error != null && !isWeak) ErrorNotice(error: error),
              ],
            ),
          );
        },
      ),
    );
  }
}
