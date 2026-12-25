// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/backup.dart';
import '../../core_api/generated/api/task.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/login_draft.dart';
import '../common/common.dart';
import '../keys/key_file_log_in_page.dart';
import '../keys/l10n/keys_localizations.dart';
import 'archive_page.dart';
import 'backup_texts.dart';
import 'files_left_page.dart';
import 'l10n/backup_localizations.dart';
import 'open_file_page.dart';
import 'opened_backup.dart';
import 'transfer_page.dart';

/// Opens a backup file or a key file, with or without an account on this
/// phone. Closes with true once the user has imported it.
class OpenBackupPage extends StatelessWidget {
  const OpenBackupPage({super.key, this.onLoggedIn});

  /// The same as [BackupFilePage.onLoggedIn].
  final ValueChanged<LoggedIn>? onLoggedIn;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return OpenFilePage(
      heading: texts.backupOpen,
      intro: texts.backupOpenIntro,
      next: (backup) => BackupFilePage(backup: backup, onLoggedIn: onLoggedIn),
    );
  }
}

/// A file that is open: whose it is, from when, and what the user can do
/// with it here and now. Whoever writes a file chooses its password and the
/// account it names, so that neither says where it comes from: only the core
/// library can tell ([BackupInfo.origin]). Closes with true once the user has
/// imported it.
class BackupFilePage extends StatefulWidget {
  const BackupFilePage({super.key, required this.backup, this.onLoggedIn});

  /// The file, which stays open as long as this page is there.
  final OpenedBackup backup;

  /// Takes what a login with the file ended with, on a phone without an
  /// account ([LoginDraft.onLoggedIn]).
  final ValueChanged<LoggedIn>? onLoggedIn;

  @override
  State<BackupFilePage> createState() => _BackupFilePageState();
}

class _BackupFilePageState extends State<BackupFilePage> {
  final _check = UserAction();
  final _import = UserTask();
  final _read = UserTask();
  ReadOnlyArchive? _archive;

  /// What came over.
  TransferReport? _report;

  /// Whether that was only the good part of a damaged file.
  bool _isPart = false;

  /// Whether the user has stopped that.
  bool _isStopped = false;

  /// How far it was when that was last heard of.
  TaskProgress? _last;

  /// Whether every message came over, but not every picture and file.
  bool _lacksFiles = false;

  @override
  void initState() {
    super.initState();
    widget.backup.hold();
  }

  @override
  void dispose() {
    _check.dispose();
    _import
      ..stop()
      ..dispose();
    _read
      ..stop()
      ..dispose();
    _archive?.dispose();
    widget.backup.release();
    super.dispose();
  }

  Future<void> _onImport() async {
    setState(() => _isStopped = false);
    await _take(acceptDamaged: false);
    if (!mounted || _import.error?.code != BackupErrorCodes.damaged) return;
    final texts = BackupLocalizations.of(context);
    final goesOn = await confirm(
      context,
      title: texts.backupDamagedTitle,
      text: texts.backupDamagedText,
      confirmLabel: texts.backupDamagedGo,
    );
    if (!mounted) return;
    _import.clear();
    if (goesOn) await _take(acceptDamaged: true);
  }

  Future<void> _take({required bool acceptDamaged}) async {
    TransferReport? report;
    _last = null;
    final isDone = await _import.run(() async {
      final task = await widget.backup.file.importIntoAccount(
        acceptDamaged: acceptDamaged,
      );
      report = await _import.follow(
        task.wait(),
        progress: task.progress().map((progress) => _last = progress),
        stop: task.cancel,
      );
    });
    if (!mounted) return;
    final error = _import.error;
    setState(() {
      _report = report;
      _isPart = acceptDamaged;
      _lacksFiles =
          !isDone &&
          (error?.code == BackupErrorCodes.filesDoNotFit ||
              (_last?.hasMessages ?? false));
      _isStopped = !isDone && error == null;
    });
  }

  Future<void> _onRead() async {
    ReadOnlyArchive? archive;
    await _read.run(() async {
      final task = await widget.backup.file.openReadOnly();
      archive = await _read.follow(
        task.wait(),
        progress: task.progress(),
        stop: task.cancel,
      );
    });
    final opened = archive;
    if (opened == null) return;
    if (!mounted) return opened.dispose();
    _archive?.dispose();
    _archive = opened;
    await openPage<void>(context, ArchivePage(archive: opened));
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      // Whose the file is depends on the keys that this phone holds.
      stream: (core) => core.security().securityState(),
      builder: (context, _) => ListenableBuilder(
        listenable: Listenable.merge([_check, _import, _read]),
        builder: (context, _) {
          final texts = BackupLocalizations.of(context);
          if (_import.running) {
            return TransferPage.ofTask(_import, heading: texts.backupImporting);
          }
          if (_read.running) {
            return TransferPage.ofTask(_read, heading: texts.backupReading);
          }
          final info = widget.backup.file.info();
          return switch (_report) {
            null when _lacksFiles => FilesLeftPage(
              isFromFile: true,
              error: _import.error,
              missing: _last?.missing,
              onAgain: _onImport,
            ),
            null => _file(context, info, session),
            final report => _Imported(report: report, isPart: _isPart),
          };
        },
      ),
    ),
  );

  Widget _file(BuildContext context, BackupInfo info, SessionState? session) {
    final texts = BackupLocalizations.of(context);
    final canImport = switch (info.origin) {
      // A key file has nothing in it that the account does not have.
      BackupOrigin.own || BackupOrigin.beforeKeyReplacement => !info.keyFile,
      BackupOrigin.unknown || BackupOrigin.notChecked => false,
    };
    // The user may still get to import it, or to log in with it.
    final canDoMore =
        info.canLogIn || canImport || info.origin == BackupOrigin.notChecked;
    final error = _import.error ?? _read.error ?? _check.error;
    return StepPage(
      heading: info.keyFile ? texts.backupOfKey : texts.backupOf,
      intro: info.keyFile ? texts.backupOfKeyText : null,
      actions: [
        if (info.canLogIn)
          UsirButton(
            key: const Key('backup.logIn'),
            label: texts.backupLogIn,
            onPressed: () => openPage<void>(
              context,
              KeyFileAccountPage(
                backup: widget.backup,
                onLoggedIn: widget.onLoggedIn,
              ),
            ),
          ),
        if (canImport)
          UsirButton(
            key: const Key('backup.import'),
            label: texts.backupImport,
            onPressed: _onImport,
          ),
        if (!info.keyFile)
          UsirButton(
            key: const Key('backup.read'),
            label: texts.backupRead,
            rank: canDoMore ? ButtonRank.secondary : ButtonRank.primary,
            onPressed: _onRead,
          ),
      ],
      children: [
        if (_isStopped) NoticeCard(text: texts.backupStopped, announce: true),
        if (error != null)
          ErrorNotice(
            error: error,
            // What came over before that stays.
            text: _import.error?.code == CoreErrorCodes.archiveStorageFull
                ? texts.backupErrorImportFull
                : backupErrorText(context, error),
          ),
        Section(
          footer: canImport ? texts.backupImportText : null,
          children: [
            SectionRow(title: texts.backupAccount, subtitle: info.userId),
            SectionRow(
              title: texts.backupTime,
              subtitle: fullTime(
                context,
                DateTime.fromMillisecondsSinceEpoch(info.createdAtMs),
              ),
            ),
          ],
        ),
        ?(info.keyFile
            ? _aboutKeyFile(context, info)
            : _aboutBackup(texts, info, session)),
      ],
    );
  }

  /// Nobody has told yet whose keys are in the file.
  Widget _notChecked(BackupLocalizations texts) => NoticeCard(
    title: texts.backupNotChecked,
    text: texts.backupNotCheckedText,
    actions: [
      UsirButton(
        key: const Key('backup.check'),
        label: CommonLocalizations.of(context).commonRetry,
        rank: ButtonRank.plain,
        expand: false,
        busy: _check.running,
        onPressed: () => _check.run(widget.backup.file.checkOrigin),
      ),
    ],
  );

  Widget _aboutBackup(
    BackupLocalizations texts,
    BackupInfo info,
    SessionState? session,
  ) => switch (info.origin) {
    BackupOrigin.own => NoticeCard(
      tone: Tone.warning,
      title: texts.backupImportOwn,
      text: texts.backupImportOwnText,
    ),
    BackupOrigin.beforeKeyReplacement => NoticeCard(
      tone: Tone.warning,
      title: texts.backupBefore,
      text: texts.backupBeforeText,
    ),
    BackupOrigin.unknown => NoticeCard(
      title: texts.backupUnknown,
      text: switch (session) {
        null || SessionState(userId: null) => texts.backupUnknownSignedOut,
        SessionState(:final userId) when userId != info.userId =>
          texts.backupUnknownOther,
        SessionState(
          reason: SessionReason.accountDeleted || SessionReason.accountGone,
        ) =>
          texts.backupUnknownDeleted,
        SessionState(isLoggedIn: false) => texts.backupUnknownLoggedOut,
        _ => texts.backupUnknownKeys,
      },
    ),
    BackupOrigin.notChecked => _notChecked(texts),
  };

  Widget? _aboutKeyFile(BuildContext context, BackupInfo info) {
    final texts = BackupLocalizations.of(context);
    final keyTexts = KeysLocalizations.of(context);
    return switch (info.origin) {
      BackupOrigin.own => NoticeCard(
        tone: Tone.success,
        text: texts.backupKeyFileGood,
      ),
      BackupOrigin.beforeKeyReplacement => NoticeCard(
        tone: Tone.warning,
        text: keyTexts.keysBackupEarlier,
      ),
      // The next page says what there is to know about logging in with it.
      BackupOrigin.unknown when info.canLogIn => null,
      BackupOrigin.unknown => NoticeCard(
        tone: Tone.warning,
        text: keyTexts.keysBackupOtherFile,
      ),
      BackupOrigin.notChecked => _notChecked(texts),
    };
  }
}

/// What came over from a file, and what did not.
class _Imported extends StatelessWidget {
  const _Imported({required this.report, required this.isPart});

  final TransferReport report;

  /// Whether the file is damaged, and this is what comes before that.
  final bool isPart;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return PageResult(
      result: true,
      child: StepPage(
        heading: texts.backupImported,
        intro: texts.backupImportedCount(
          report.messages,
          report.conversations,
          report.files,
        ),
        actions: [
          UsirButton(
            key: const Key('backup.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context, true),
          ),
        ],
        children: [
          if (isPart)
            NoticeCard(tone: Tone.warning, text: texts.backupImportedPart),
          if (report.leftOut > 0)
            NoticeCard(
              tone: Tone.warning,
              text: texts.backupImportedLeftOut(report.leftOut),
            ),
          if (report.needsUpdate)
            NoticeCard(
              tone: Tone.warning,
              title: texts.backupImportedUpdate,
              text: texts.backupImportedUpdateText,
            ),
          if (report.unsent > 0)
            NoticeCard(
              title: texts.backupImportedUnsent(report.unsent),
              text: texts.backupImportedUnsentText,
            ),
        ],
      ),
    );
  }
}
