// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';

/// How far [task] has come with writing or reading a file, or with getting
/// back what the server has. A page shows this in place of its own content
/// while the task runs, which is lost when the user leaves: they stay here or
/// stop it.
class TransferPage extends StatelessWidget {
  const TransferPage({
    super.key,
    required this.heading,
    required this.task,
    this.countsBytes = true,
  });

  /// What is going on.
  final String heading;

  /// The task, which runs. Whoever shows this page builds it anew with every
  /// change of the task.
  final UserTask task;

  /// Whether the task counts bytes, which the user sees; anything else only
  /// moves the line.
  final bool countsBytes;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return PopScope(
      canPop: false,
      child: StepPage(
        canLeave: false,
        heading: heading,
        intro: texts.backupStay,
        actions: [
          UsirButton(
            key: const Key('transfer.stop'),
            label: texts.backupStop,
            rank: ButtonRank.secondary,
            onPressed: task.canStop ? task.stop : null,
          ),
        ],
        children: [
          ProgressLine(
            label: switch (task.progress?.stage) {
              'check' => texts.backupStageCheck,
              'keys' => texts.backupStageKeys,
              _ => texts.backupStageMessages,
            },
            value: task.part,
            detail: switch (task.progress) {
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
    );
  }
}
