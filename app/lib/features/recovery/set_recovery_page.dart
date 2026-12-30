// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../account/reauth.dart';
import '../backup/backup_texts.dart';
import '../backup/made_up_secret.dart';
import '../backup/new_password.dart';
import '../common/common.dart';
import 'l10n/recovery_localizations.dart';

/// Shows a new recovery key and sets it up once the user has kept it, in
/// place of the recovery key or password that the account has. Closes with
/// true then.
///
/// The app asks for the app lock or for what unlocks the phone before it
/// opens this page or [RecoveryPasswordPage], except right after signing up.
class RecoveryKeyPage extends StatefulWidget {
  const RecoveryKeyPage({super.key, this.startsOver = false});

  /// Whether the account gets new encryption keys with it
  /// (`SecurityApi.resetIdentity`), for which the user shows once more that
  /// it is theirs.
  final bool startsOver;

  @override
  State<RecoveryKeyPage> createState() => _RecoveryKeyPageState();
}

class _RecoveryKeyPageState extends State<RecoveryKeyPage> {
  final _end = TextEditingController();
  String? _made;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _made ??= CoreScope.of(context).security().generateRecoveryKey();
  }

  @override
  void dispose() {
    _end.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = RecoveryLocalizations.of(context);
    final made = _made!;
    return ListenableBuilder(
      listenable: _end,
      builder: (context, _) => _SetRecoveryPage(
        startsOver: widget.startsOver,
        heading: texts.recoveryKeyHeading,
        intro: texts.recoveryKeyIntro,
        secret: _end.text.trim() == TypeBackField.endOf(made) ? made : null,
        fields: (enabled) => Column(
          spacing: Gaps.xl,
          children: [
            Section(
              footer: texts.recoveryKeyOnce,
              children: [
                MadeUpSecret(key: const Key('recovery.key'), secret: made),
              ],
            ),
            TypeBackField(
              key: const Key('recovery.end'),
              controller: _end,
              secret: made,
              enabled: enabled,
            ),
          ],
        ),
      ),
    );
  }
}

/// Sets up a recovery password that the user makes up, in place of the
/// recovery key or password that the account has. Closes with true then.
class RecoveryPasswordPage extends StatefulWidget {
  const RecoveryPasswordPage({super.key, this.startsOver = false});

  /// The same as with [RecoveryKeyPage.startsOver].
  final bool startsOver;

  @override
  State<RecoveryPasswordPage> createState() => _RecoveryPasswordPageState();
}

class _RecoveryPasswordPageState extends State<RecoveryPasswordPage> {
  NewPassword? _password;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _password ??= NewPassword(CoreScope.of(context).security());
  }

  @override
  void dispose() {
    _password?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = RecoveryLocalizations.of(context);
    final password = _password!;
    return ListenableBuilder(
      listenable: password,
      builder: (context, _) => _SetRecoveryPage(
        startsOver: widget.startsOver,
        heading: texts.recoveryPasswordHeading,
        intro: texts.recoveryPasswordIntro,
        secret: password.value,
        onReused: password.refuse,
        // What the app would make up is a recovery key.
        fields: (enabled) => NewPasswordFields(
          password: password,
          offersOne: false,
          enabled: enabled,
        ),
      ),
    );
  }
}

/// What the two pages have in common: the button that sets up the secret,
/// when it can do so, and what went wrong.
class _SetRecoveryPage extends StatefulWidget {
  const _SetRecoveryPage({
    required this.startsOver,
    required this.heading,
    required this.intro,
    required this.secret,
    this.onReused,
    required this.fields,
  });

  final bool startsOver;

  final String heading;
  final String intro;

  /// The recovery key or password, once the user has shown that they have
  /// it; `null` before.
  final String? secret;

  /// Called when the account has had this [secret] before and cannot have it
  /// again.
  final VoidCallback? onReused;

  /// What the user fills in, by whether they can change it now.
  final Widget Function(bool enabled) fields;

  @override
  State<_SetRecoveryPage> createState() => _SetRecoveryPageState();
}

class _SetRecoveryPageState extends State<_SetRecoveryPage> {
  final _set = UserAction();

  @override
  void didUpdateWidget(_SetRecoveryPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    // What went wrong was about the one before.
    if (widget.secret != oldWidget.secret) _set.clear();
  }

  @override
  void dispose() {
    _set.dispose();
    super.dispose();
  }

  Future<void> _go(String secret) async {
    final security = CoreScope.of(context).security();
    Reauth? reauth;
    final went = await _set.run(
      () async => widget.startsOver
          ? reauth = await security.resetIdentity(secret: secret)
          : await security.setRecovery(secret: secret),
    );
    if (!mounted) return;
    if (!went) {
      if (_set.error?.code == BackupErrorCodes.secretReused) {
        widget.onReused?.call();
      }
      return;
    }
    if (reauth case final reauth?) {
      final texts = RecoveryLocalizations.of(context);
      final isDone = await verifyAgain(
        context,
        reauth: reauth,
        texts: ReauthTexts(
          heading: texts.recoveryReset,
          intro: texts.recoveryResetVerify,
          action: texts.recoveryResetGo,
        ),
      );
      if (!isDone || !mounted) return;
    }
    closePageOf(context, true);
  }

  @override
  Widget build(BuildContext context) => SecretScreen(
    child: CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, state) => ListenableBuilder(
        listenable: _set,
        builder: (context, _) {
          final common = CommonLocalizations.of(context);
          final secret = widget.secret;
          // The core library makes the encryption identity of a new account
          // on its own, as soon as it reaches the server.
          final isReady =
              widget.startsOver || state?.encryption == EncryptionState.ready;
          return PopScope(
            // Whoever leaves in between does not learn whether the secret
            // counts now or the one before it still does.
            canPop: !_set.running,
            child: StepPage(
              heading: widget.heading,
              intro: widget.intro,
              actions: [
                UsirButton(
                  key: const Key('recovery.set'),
                  label: widget.startsOver
                      ? common.commonNext
                      : common.commonDone,
                  busy: _set.running,
                  onPressed: isReady && secret != null
                      ? () => _go(secret)
                      : null,
                ),
              ],
              children: [
                widget.fields(!_set.running),
                if (state != null && !isReady)
                  NoticeCard(
                    text: RecoveryLocalizations.of(context).recoveryNotReady,
                  ),
                if (_set.error case final error?)
                  ErrorNotice(
                    error: error,
                    text: backupErrorText(context, error),
                  ),
              ],
            ),
          );
        },
      ),
    ),
  );
}
