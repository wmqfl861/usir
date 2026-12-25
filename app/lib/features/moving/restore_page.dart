// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/backup.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/transfer_page.dart';
import '../common/common.dart';
import '../me/privacy_page.dart';
import 'l10n/moving_localizations.dart';
import 'restore_errors.dart';
import 'verify_phones_page.dart';

/// Restoring from the server, which gives what has come back.
class _Restore extends UserTask {
  /// Runs it, with the recovery key or password where this phone needs one.
  /// Null when it failed or was stopped.
  Future<TransferReport?> go(BackupApi backup, {String? secret}) async {
    TransferReport? report;
    await run(() async {
      final task = await backup.restoreFromServer(secret: secret);
      report = await follow(
        task.wait(),
        progress: task.progress(),
        stop: task.cancel,
      );
    });
    return report;
  }
}

/// Gets back what the server still has of the account: says what that is
/// and what it is not, and has the user open it, with the old phone or with
/// what they have kept for this. A phone that has the encryption keys needs
/// neither. Closes with true once it is done.
class RestorePage extends StatefulWidget {
  const RestorePage({super.key});

  @override
  State<RestorePage> createState() => _RestorePageState();
}

class _RestorePageState extends State<RestorePage> {
  final _restore = _Restore();

  /// What has come back.
  TransferReport? _report;

  @override
  void dispose() {
    _restore
      ..stop()
      ..dispose();
    super.dispose();
  }

  void _take(TransferReport? report) {
    if (mounted && report != null) setState(() => _report = report);
  }

  Future<void> _go() async =>
      _take(await _restore.go(CoreScope.of(context).backup()));

  Future<void> _askOldPhone() async {
    _restore.clear();
    final security = CoreScope.of(context).security();
    final isVerified = await openPage<bool>(
      context,
      VerifyPhonesPage(isNewPhone: true, start: security.startVerification),
    );
    if (isVerified == true && mounted) await _go();
  }

  Future<void> _askUser(RecoveryState has, {required bool hasPhone}) async {
    _restore.clear();
    _take(
      await openPage<TransferReport>(
        context,
        RecoverySecretPage(has: has, hasPhone: hasPhone),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => ListenableBuilder(
        listenable: _restore,
        builder: (context, _) {
          final texts = MovingLocalizations.of(context);
          if (_restore.isUnderWay) {
            return TransferPage.ofTask(
              _restore,
              heading: texts.movingRestoring,
              countsBytes: false,
            );
          }
          return switch ((_report, security)) {
            (final report?, _) => _Restored(report: report),
            (_, final security?) => _before(
              context,
              security,
              hasPhone: session?.phase == SessionPhase.takeoverPending,
            ),
            _ => UsirPage.custom(
              title: texts.movingServer,
              body: const PageLoading(),
            ),
          };
        },
      ),
    ),
  );

  Widget _before(
    BuildContext context,
    SecurityState security, {
    required bool hasPhone,
  }) {
    final texts = MovingLocalizations.of(context);
    final has = security.recovery;
    final isLocked = security.encryption == EncryptionState.notHeld;
    // The key of a key identity opens them, too, unless the server does not
    // give them back.
    final canGo = !isLocked || security.keyIdentity;
    final canAsk = isLocked && hasPhone;
    final hasSecret = !canGo && has != RecoveryState.missing;
    final isBusy = _restore.running;
    return StepPage(
      heading: texts.movingServer,
      intro: canAsk && hasSecret
          ? texts.movingRestoreLocked
          : texts.movingRestoreIntro,
      actions: [
        if (canAsk)
          UsirButton(
            key: const Key('restore.oldPhone'),
            label: texts.movingOldPhoneGo,
            onPressed: isBusy ? null : _askOldPhone,
          ),
        if (hasSecret)
          UsirButton(
            key: const Key('restore.secret'),
            label: texts.movingSecret(has.name),
            rank: canAsk ? ButtonRank.secondary : ButtonRank.primary,
            onPressed: isBusy ? null : () => _askUser(has, hasPhone: hasPhone),
          ),
        if (canGo)
          UsirButton(
            key: const Key('restore.go'),
            label: texts.movingRestoreGo,
            rank: canAsk ? ButtonRank.secondary : ButtonRank.primary,
            busy: isBusy,
            onPressed: _go,
          ),
      ],
      children: [
        // The page has been away while the task ran, and the user sees its top
        // first.
        if (_restore.error case final error?
            // The page shows by now what the phone needs.
            when !isLocked || error.code != RestoreErrorCodes.notHeld)
          RestoreError(error: error, hasPhone: hasPhone)
        else if (isLocked && has == RecoveryState.missing)
          NoRecoveryNotice(hasPhone: hasPhone),
        Section(
          title: texts.movingRestoreNot,
          children: [
            SectionRow(
              leading: const Icon(Icons.sync_alt),
              title: texts.movingRestoreDirect,
              subtitle: texts.movingRestoreDirectText,
            ),
            SectionRow(
              leading: const Icon(Icons.auto_delete_outlined),
              title: texts.movingRestoreOld,
              subtitle: texts.movingRestoreOldText,
            ),
            SectionRow(
              leading: const Icon(Icons.drive_file_rename_outline),
              title: texts.movingRestoreWho,
              subtitle: texts.movingRestoreWhoText,
            ),
            SectionRow(
              leading: const Icon(Icons.how_to_reg_outlined),
              title: texts.movingRestoreContacts,
              subtitle: texts.movingRestoreContactsText,
            ),
            SectionRow(
              leading: const Icon(Icons.shield_outlined),
              title: texts.movingRestoreSettings,
              subtitle: texts.movingRestoreSettingsText,
            ),
          ],
        ),
      ],
    );
  }
}

/// Asks for the recovery key or password and restores with it. Closes with
/// the [TransferReport] once that is done, and with null when the user has
/// stopped it.
class RecoverySecretPage extends StatefulWidget {
  const RecoverySecretPage({
    super.key,
    required this.has,
    required this.hasPhone,
  });

  /// Which of the two the account has, as far as this phone knows.
  final RecoveryState has;

  /// Whether the old phone is still logged in.
  final bool hasPhone;

  @override
  State<RecoverySecretPage> createState() => _RecoverySecretPageState();
}

class _RecoverySecretPageState extends State<RecoverySecretPage> {
  final _restore = _Restore();
  final _secret = TextEditingController();

  @override
  void dispose() {
    _restore
      ..stop()
      ..dispose();
    _secret.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final report = await _restore.go(
      CoreScope.of(context).backup(),
      secret: _secret.text,
    );
    if (!mounted || _restore.error != null) return;
    closePageOf(context, report);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_restore, _secret]),
    builder: (context, _) {
      final texts = MovingLocalizations.of(context);
      if (_restore.isUnderWay) {
        return TransferPage.ofTask(
          _restore,
          heading: texts.movingRestoring,
          countsBytes: false,
        );
      }
      final isKey = widget.has == RecoveryState.key;
      final kind = widget.has.name;
      final isBusy = _restore.running;
      return SecretScreen(
        child: StepPage(
          heading: texts.movingSecret(kind),
          intro: texts.movingSecretText(kind),
          actions: [
            UsirButton(
              key: const Key('restore.go'),
              label: texts.movingRestoreGo,
              busy: isBusy,
              onPressed: _secret.text.trim().isEmpty ? null : _go,
            ),
          ],
          children: [
            SecretField(
              key: const Key('restore.field'),
              controller: _secret,
              label: texts.movingSecretField(kind),
              helper: isKey ? texts.movingSecretKeyHint : null,
              enabled: !isBusy,
              autofocus: true,
              onChanged: (_) => _restore.clear(),
            ),
            if (_restore.error case final error?)
              RestoreError(error: error, hasPhone: widget.hasPhone),
          ],
        ),
      );
    },
  );
}

/// What has come back, and what has not.
class _Restored extends StatelessWidget {
  const _Restored({required this.report});

  final TransferReport report;

  @override
  Widget build(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    return PageResult(
      result: true,
      child: StepPage(
        heading: texts.movingRestored,
        intro: texts.movingRestoredText,
        actions: [
          UsirButton(
            key: const Key('restore.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context, true),
          ),
        ],
        children: [
          if (report.noMessageKeys)
            NoticeCard(
              tone: Tone.warning,
              title: texts.movingRestoredLocked,
              text: texts.movingRestoredLockedText,
            ),
          const _SettingsAgain(),
        ],
      ),
    );
  }
}

/// Reminds the user of the settings of private chats, which no server has.
/// Not on a phone that had the account before, whose settings are here.
class _SettingsAgain extends StatelessWidget {
  const _SettingsAgain();

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().settings(),
    builder: (context, settings) {
      if (settings == null || settings.neverServer || settings.hideIp) {
        return const SizedBox.shrink();
      }
      final texts = MovingLocalizations.of(context);
      return NoticeCard(
        title: texts.movingRestoredSettings,
        text: texts.movingRestoredSettingsText,
        actions: [
          UsirButton(
            key: const Key('restore.settings'),
            label: texts.movingRestoredSettingsGo,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: () => openPage<void>(context, const PrivacyPage()),
          ),
        ],
      );
    },
  );
}
