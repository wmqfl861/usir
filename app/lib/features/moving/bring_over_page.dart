// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/backup_file_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/opened_backup.dart';
import '../common/common.dart';
import '../recovery/reset_identity_page.dart';
import 'l10n/moving_localizations.dart';
import 'migration_page.dart';
import 'restore_page.dart';

/// How the messages of the account, and the encryption keys without which
/// this phone reads and sends nothing encrypted, come to a phone where the
/// user has just logged in: straight from the old phone as long as that is
/// logged in, with a backup file, from the server, or not at all. One way can
/// add what another one lacks.
class BringOverPage extends StatefulWidget {
  /// For later: a page above the others.
  const BringOverPage({super.key})
    : _occasion = _Occasion.later,
      backup = null,
      onDone = null;

  /// The first page as long as the account is in use on another phone, too.
  /// It moves here once the user goes on, and nothing more can come from the
  /// other one afterwards.
  const BringOverPage.takeover({super.key, this.backup})
    : _occasion = _Occasion.takeover,
      onDone = null;

  /// The first page after logging in to an account that is on no other
  /// phone.
  const BringOverPage.back({
    super.key,
    this.backup,
    required VoidCallback this.onDone,
  }) : _occasion = _Occasion.back;

  final _Occasion _occasion;

  /// The backup file that the user has logged in with, which somebody holds
  /// as long as this page is there.
  final OpenedBackup? backup;

  /// Leads on to the app.
  final VoidCallback? onDone;

  @override
  State<BringOverPage> createState() => _BringOverPageState();
}

/// When the page comes up.
enum _Occasion { takeover, back, later }

/// The ways.
enum _Way { phone, fileHere, file, server, startOver }

class _BringOverPageState extends State<BringOverPage> {
  final _complete = UserAction();
  final _giveUp = UserAction();

  /// The ways that the user is through with.
  final _done = <_Way>{};

  /// Whether messages have come over.
  bool get _cameOver => _done.any((way) => way != _Way.startOver);

  @override
  void dispose() {
    _complete.dispose();
    _giveUp.dispose();
    super.dispose();
  }

  Future<void> _go(_Way way, Widget page) async {
    _complete.clear();
    _giveUp.clear();
    final isDone = await openPage<bool>(context, page);
    if (isDone == true && mounted) setState(() => _done.add(way));
  }

  /// Ends the takeover: the account is on this phone from now on.
  Future<void> _onComplete({required bool lacksKeys}) async {
    final texts = MovingLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    if (_done.isEmpty) {
      final sure = await confirm(
        context,
        title: texts.movingWithoutTitle,
        text: [
          texts.movingWithoutText,
          if (lacksKeys) texts.movingWithoutKeys,
        ].join('\n\n'),
        confirmLabel: texts.movingWithout,
      );
      if (!sure || !mounted) return;
    }
    _giveUp.clear();
    await _complete.run(auth.completeTakeover);
  }

  /// Gives the takeover up: the account stays on the other phone.
  Future<void> _onGiveUp() async {
    final texts = MovingLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    if (_cameOver) {
      final sure = await confirm(
        context,
        title: texts.movingCancelTitle,
        text: texts.movingCancelText,
        confirmLabel: texts.movingCancel,
        danger: true,
      );
      if (!sure || !mounted) return;
    }
    _complete.clear();
    await _giveUp.run(() => auth.logOut(keepMessages: true));
  }

  Future<void> _onLater({required bool lacksKeys}) async {
    final texts = MovingLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.movingLaterTitle,
      text: [
        if (lacksKeys) texts.movingWithoutKeys,
        texts.movingLaterText(BackupLocalizations.of(context).backupTitle),
      ].join('\n\n'),
      confirmLabel: texts.movingLater,
    );
    if (sure) widget.onDone!();
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.security().securityState(),
    builder: (context, security) => ListenableBuilder(
      listenable: Listenable.merge([_complete, _giveUp]),
      builder: (context, _) {
        final texts = MovingLocalizations.of(context);
        final lacksKeys = security?.encryption == EncryptionState.notHeld;
        final isTakeover = widget._occasion == _Occasion.takeover;
        final error = _complete.error ?? _giveUp.error;
        return StepPage(
          heading: texts.movingTitle,
          intro: switch (widget._occasion) {
            _Occasion.takeover => texts.movingTakeover,
            _Occasion.back => texts.movingBack,
            _Occasion.later when lacksKeys => texts.movingNotHeld,
            _Occasion.later => texts.movingMore,
          },
          actions: _actions(context, lacksKeys: lacksKeys),
          children: [
            if (error != null) ErrorNotice(error: error),
            if (_cameOver)
              NoticeCard(
                tone: Tone.success,
                text: texts.movingCame,
                announce: true,
              ),
            Section(
              title: texts.movingWays,
              footer: isTakeover ? texts.movingTakeoverStay : null,
              children: [
                if (isTakeover)
                  _way(
                    context,
                    _Way.phone,
                    key: const Key('moving.phone'),
                    icon: Icons.phonelink_ring_outlined,
                    title: texts.movingPhone,
                    subtitle: texts.movingPhoneText,
                    page: MigrationPage(
                      isNewPhone: true,
                      start: CoreScope.of(context).backup().receiveFromOldPhone,
                    ),
                  ),
                if (widget.backup case final backup?)
                  _way(
                    context,
                    _Way.fileHere,
                    key: const Key('moving.fileHere'),
                    icon: Icons.task_outlined,
                    title: texts.movingFileHere,
                    subtitle: texts.movingFileHereText(
                      fullTime(
                        context,
                        DateTime.fromMillisecondsSinceEpoch(
                          backup.file.info().createdAtMs,
                        ),
                      ),
                    ),
                    page: BackupFilePage(backup: backup),
                  ),
                _way(
                  context,
                  _Way.file,
                  key: const Key('moving.file'),
                  icon: Icons.folder_open_outlined,
                  title: texts.movingFile,
                  subtitle: isTakeover
                      ? texts.movingFileTakeoverText
                      : texts.movingFileText,
                  page: const OpenBackupPage(),
                ),
                _way(
                  context,
                  _Way.server,
                  key: const Key('moving.server'),
                  icon: Icons.cloud_download_outlined,
                  title: texts.movingServer,
                  subtitle: texts.movingServerText,
                  page: const RestorePage(),
                ),
                if (lacksKeys)
                  _way(
                    context,
                    _Way.startOver,
                    key: const Key('moving.startOver'),
                    icon: Icons.restart_alt,
                    title: texts.movingNone,
                    subtitle: texts.movingNoneText,
                    page: const ResetIdentityPage(),
                  ),
              ],
            ),
          ],
        );
      },
    ),
  );

  Widget _way(
    BuildContext context,
    _Way way, {
    required Key key,
    required IconData icon,
    required String title,
    required String subtitle,
    required Widget page,
  }) => SectionRow(
    key: key,
    leading: Icon(icon),
    title: title,
    subtitle: subtitle,
    trailing: _done.contains(way)
        ? Icon(
            Icons.check_circle,
            color: UsirColors.of(context).success,
            semanticLabel: MovingLocalizations.of(context).movingIsHere,
          )
        : null,
    onTap: _complete.running || _giveUp.running ? null : () => _go(way, page),
  );

  List<Widget> _actions(BuildContext context, {required bool lacksKeys}) {
    final texts = MovingLocalizations.of(context);
    final isReady = _done.isNotEmpty;
    return switch (widget._occasion) {
      _Occasion.takeover => [
        UsirButton(
          key: const Key('moving.start'),
          label: isReady ? texts.movingStart : texts.movingWithout,
          rank: isReady ? ButtonRank.primary : ButtonRank.secondary,
          busy: _complete.running,
          onPressed: _giveUp.running
              ? null
              : () => _onComplete(lacksKeys: lacksKeys),
        ),
        UsirButton(
          key: const Key('moving.giveUp'),
          label: texts.movingCancel,
          rank: ButtonRank.plain,
          busy: _giveUp.running,
          onPressed: _complete.running ? null : _onGiveUp,
        ),
      ],
      _Occasion.back => [
        UsirButton(
          key: const Key('moving.start'),
          label: isReady ? texts.movingStart : texts.movingLater,
          rank: isReady ? ButtonRank.primary : ButtonRank.secondary,
          onPressed: isReady
              ? widget.onDone
              : () => _onLater(lacksKeys: lacksKeys),
        ),
      ],
      _Occasion.later => [
        if (isReady)
          UsirButton(
            key: const Key('moving.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context),
          ),
      ],
    };
  }
}
