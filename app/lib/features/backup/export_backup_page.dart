// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/backup.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import 'backup_texts.dart';
import 'l10n/backup_localizations.dart';
import 'new_password.dart';
import 'transfer_page.dart';

/// Writes a backup file with a password of the user, and hands it to
/// wherever they want to keep it. These are two steps: writing it can take
/// minutes, and the user is back at the phone when the system asks them for
/// a place.
class ExportBackupPage extends StatefulWidget {
  /// Everything of the account on this phone.
  const ExportBackupPage({super.key}) : archive = null;

  /// What is in [archive], once more.
  const ExportBackupPage.again({
    super.key,
    required ReadOnlyArchive this.archive,
  });

  /// What the file is of, when it is not the account.
  final ReadOnlyArchive? archive;

  @override
  State<ExportBackupPage> createState() => _ExportBackupPageState();
}

class _ExportBackupPageState extends State<ExportBackupPage> {
  final _export = UserTask();
  final _keep = UserAction();
  NewPassword? _password;
  late SystemServices _system;

  /// The file, while only the app has it.
  String? _path;

  /// What is in it.
  TransferReport? _report;

  /// Whether the pictures, voice messages and files go into it.
  bool _withFiles = true;

  /// Whether the user has it now.
  bool _isKept = false;

  /// Whether the user has closed the system's dialog without saving.
  bool _notKept = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _system = SystemScope.of(context);
    _password ??= NewPassword(CoreScope.of(context).security());
  }

  @override
  void dispose() {
    _export
      ..stop()
      ..dispose();
    _keep.dispose();
    _password?.dispose();
    if (_path case final path?) _system.deleteFile(path);
    super.dispose();
  }

  Future<void> _go(String password, {bool withFiles = true}) async {
    final backup = CoreScope.of(context).backup();
    final archive = widget.archive;
    // Whoever holds a file of the account and its password has the account.
    if (archive == null) {
      final isOwner = await confirmOwner(
        context,
        reason: BackupLocalizations.of(context).backupExport,
      );
      if (!isOwner || !mounted) return;
    }
    _withFiles = withFiles;
    await _export.run(() async {
      final path = await _system.newFile();
      var isWritten = false;
      try {
        final task = await (archive == null
            ? backup.exportBackup(
                path: path,
                password: password,
                withFiles: withFiles,
              )
            : archive.exportAgain(
                path: path,
                password: password,
                withFiles: withFiles,
              ));
        final report = await _export.follow(
          task.wait(),
          progress: task.progress(),
          stop: task.cancel,
        );
        if (!mounted) return;
        isWritten = true;
        setState(() {
          _path = path;
          _report = report;
        });
      } finally {
        if (!isWritten) await _system.deleteFile(path);
      }
    });
  }

  Future<void> _onKeep(String path) async {
    final texts = BackupLocalizations.of(context);
    // The day tells several files apart; whose they are stays out of it.
    final name = switch (widget.archive) {
      null => texts.backupFileName(fileDay(clock.now())),
      final archive => texts.backupArchiveFileName(
        fileDay(
          DateTime.fromMillisecondsSinceEpoch(archive.info().createdAtMs),
        ),
      ),
    };
    setState(() => _notKept = false);
    var isKept = false;
    final went = await _keep.run(
      () async => isKept = await _system.keepFile(path, name: name),
    );
    if (!mounted || !went) return;
    setState(() {
      _isKept = isKept;
      _notKept = !isKept;
    });
  }

  Future<void> _onLeave() async {
    final texts = BackupLocalizations.of(context);
    final leaves = await confirm(
      context,
      title: texts.backupDropTitle,
      text: texts.backupDropText,
      confirmLabel: texts.backupDrop,
      danger: true,
    );
    if (leaves && mounted) closePageOf<void>(context);
  }

  /// Whether a file of the account gets its keys, asked again whenever the
  /// security of the account changes. Null when the core library cannot tell.
  static Stream<bool?> _hasKeys(UsirApp core) {
    final backup = core.backup();
    return core.security().securityState().asyncMap((_) async {
      try {
        return await backup.backupHasKeys();
      } on UsirError {
        return null;
      }
    });
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => CoreValue(
        arguments: [session?.phase, session?.reason],
        stream: _hasKeys,
        builder: (context, hasKeys) => ListenableBuilder(
          listenable: Listenable.merge([_export, _keep, _password]),
          builder: (context, _) {
            if (_export.running) {
              return TransferPage.ofTask(
                _export,
                heading: BackupLocalizations.of(context).backupExporting,
              );
            }
            return switch ((_path, _report)) {
              (_, final report?) when _isKept => _saved(context, report),
              (final path?, _) => _written(context, path),
              _ => _form(context, session, security, hasKeys ?? true),
            };
          },
        ),
      ),
    ),
  );

  Widget _form(
    BuildContext context,
    SessionState? session,
    SecurityState? security,
    bool accountHasKeys,
  ) {
    final texts = BackupLocalizations.of(context);
    final isAgain = widget.archive != null;
    if (!isAgain && security?.keyReplacement == KeyReplacement.underWay) {
      return StepPage(
        heading: texts.backupExport,
        children: [
          NoticeCard(
            tone: Tone.warning,
            text: texts.backupErrorHalfReplaced,
            actions: [
              UsirButton(
                key: const Key('export.replaceKey'),
                label: KeysLocalizations.of(context).keysReplaceGoOn,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: () =>
                    openPage<void>(context, const ReplaceKeyPage()),
              ),
            ],
          ),
        ],
      );
    }
    final hasKeys = !isAgain && accountHasKeys;
    final isKey = security?.keyIdentity ?? false;
    final password = _password!;
    final value = password.value;
    return SecretScreen(
      child: StepPage(
        heading: isAgain ? texts.backupAgain : texts.backupExport,
        intro: isAgain
            ? texts.backupAgainIntro
            : hasKeys
            ? texts.backupExportIntro
            : texts.backupExportReadOnlyIntro,
        actions: [
          UsirButton(
            key: const Key('export.go'),
            label: texts.backupExportGo,
            onPressed: value == null ? null : () => _go(value),
          ),
        ],
        children: [
          // The page has been away for as long as the task ran, and the user
          // sees its top first.
          if (_export.error case final error?)
            if (error.code == BackupErrorCodes.filesDoNotFit)
              NoticeCard(
                tone: Tone.danger,
                title: texts.backupNoSpace,
                text: [
                  texts.backupNoSpaceText,
                  // What is only read goes to no other phone.
                  if (!isAgain) texts.backupNoSpaceMove,
                ].join('\n\n'),
                announce: true,
                actions: [
                  UsirButton(
                    key: const Key('export.withoutFiles'),
                    label: texts.backupWithoutFiles,
                    rank: ButtonRank.plain,
                    expand: false,
                    onPressed: value == null
                        ? null
                        : () => _go(value, withFiles: false),
                  ),
                ],
              )
            else
              ErrorNotice(error: error, text: backupErrorText(context, error)),
          if (!isAgain && !hasKeys)
            NoticeCard(
              tone: Tone.warning,
              title: texts.backupOnlyRead,
              text: _whyOnlyRead(texts, session, security),
            ),
          NewPasswordFields(password: password),
          NoticeCard(
            tone: Tone.warning,
            title: texts.backupSecret,
            text: [
              texts.backupSecretText(switch ((hasKeys, isKey)) {
                (false, _) => 'read',
                (true, true) => 'key',
                (true, false) => 'other',
              }),
              if (hasKeys) texts.backupLeakedText(isKey ? 'key' : 'other'),
            ].join('\n\n'),
          ),
          if (isAgain)
            NoticeCard(
              title: texts.backupAgainKeep,
              text: texts.backupAgainKeepText,
            ),
        ],
      ),
    );
  }

  /// Why the file of the account gets no keys.
  static String _whyOnlyRead(
    BackupLocalizations texts,
    SessionState? session,
    SecurityState? security,
  ) {
    if (security?.keyIdentity ?? false) return texts.backupOnlyReadNoKey;
    if (session != null && !session.isLoggedIn) {
      return texts.backupOnlyReadLoggedOut;
    }
    return security?.encryption == EncryptionState.settingUp
        ? texts.backupOnlyReadNotReady
        : texts.backupOnlyReadNotHeld;
  }

  /// The file is there, and goes with this page unless the user saves it.
  Widget _written(BuildContext context, String path) {
    final texts = BackupLocalizations.of(context);
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && !_keep.running) _onLeave();
      },
      child: StepPage(
        heading: texts.backupKeepHeading,
        intro: texts.backupKeepText,
        actions: [
          UsirButton(
            key: const Key('export.keep'),
            label: texts.backupKeep,
            busy: _keep.running,
            onPressed: () => _onKeep(path),
          ),
        ],
        children: [
          if (_notKept)
            NoticeCard(
              tone: Tone.danger,
              text: texts.backupNotKept,
              announce: true,
            ),
          if (_keep.error case final error?)
            ErrorNotice(error: error, text: backupErrorText(context, error)),
        ],
      ),
    );
  }

  /// The user has the file.
  Widget _saved(BuildContext context, TransferReport report) {
    final texts = BackupLocalizations.of(context);
    return StepPage(
      heading: texts.backupSaved,
      intro: texts.backupSavedCount(
        report.messages,
        report.conversations,
        report.files,
      ),
      actions: [
        UsirButton(
          key: const Key('export.done'),
          label: CommonLocalizations.of(context).commonDone,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        if (report.leftOut > 0)
          NoticeCard(
            tone: Tone.warning,
            text: texts.backupSavedLeftOut(report.leftOut),
          ),
        if (!_withFiles)
          NoticeCard(tone: Tone.warning, text: texts.backupSavedWithoutFiles),
        Section(
          children: [
            SectionRow(
              leading: const Icon(Icons.devices_outlined),
              title: texts.backupSavedElsewhere,
              subtitle: texts.backupSavedElsewhereText,
            ),
            if (widget.archive == null)
              SectionRow(
                leading: const Icon(Icons.event_repeat_outlined),
                title: texts.backupSavedAgain,
                subtitle: texts.backupSavedAgainText,
              )
            else
              SectionRow(
                leading: const Icon(Icons.inventory_2_outlined),
                title: texts.backupAgainKeep,
                subtitle: texts.backupAgainKeepText,
              ),
          ],
        ),
      ],
    );
  }
}
