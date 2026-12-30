// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';

/// How far the messages have come on their way to or from a file, the server
/// or another phone. A page shows this in place of its own content while that
/// goes on, which is lost when the user leaves: they stay here or stop it, and
/// the phone does not fall asleep.
class TransferPage extends StatelessWidget {
  const TransferPage({
    super.key,
    required this.heading,
    this.intro,
    required this.progress,
    required this.onStop,
    this.countsBytes = true,
    this.line,
  });

  /// Shows how far [task] is, which runs. Whoever shows this builds it anew
  /// with every change of the task.
  TransferPage.ofTask(
    UserTask task, {
    super.key,
    required this.heading,
    this.countsBytes = true,
    this.line,
  }) : intro = null,
       progress = task.progress,
       onStop = task.canStop ? task.stop : null;

  /// What is going on.
  final String heading;

  /// What the user has to do, or not to do, meanwhile; by default to stay on
  /// this page.
  final String? intro;

  /// How far it is; null until somebody has said so.
  final TaskProgress? progress;

  /// Stops it; null while it cannot be stopped.
  final VoidCallback? onStop;

  /// Whether [progress] counts bytes, which the user sees; anything else
  /// only moves the line.
  final bool countsBytes;

  /// Shows how far something else than the messages is, which has none of the
  /// steps that [progress] has here.
  final ProgressLine? line;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return PopScope(
      canPop: false,
      child: KeepScreenOn(
        child: StepPage(
          canLeave: false,
          heading: heading,
          intro: intro ?? texts.backupStay,
          actions: [
            UsirButton(
              key: const Key('transfer.stop'),
              label: texts.backupStop,
              rank: ButtonRank.secondary,
              onPressed: onStop,
            ),
          ],
          children: [
            line ??
                ProgressLine(
                  label: switch (progress?.stage) {
                    'check' => texts.backupStageCheck,
                    'keys' => texts.backupStageKeys,
                    'files' => texts.backupStageFiles,
                    _ => texts.backupStageMessages,
                  },
                  value: progress?.part,
                  detail: switch (progress) {
                    TaskProgress(:final done, :final total?) when countsBytes =>
                      texts.backupProgress(
                        byteSize(context, done.toInt()),
                        byteSize(context, total.toInt()),
                      ),
                    _ => null,
                  },
                ),
          ],
        ),
      ),
    );
  }
}
