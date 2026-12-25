// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'backup_texts.dart';
import 'l10n/backup_localizations.dart';

/// What is still to come, by what the core library says about an import from a
/// file or from the old phone.
extension FilesToCome on TaskProgress {
  /// Whether every message is here, and only the pictures, voice messages and
  /// files are coming in, which are the last.
  bool get hasMessages => stage == 'files';

  /// How many bytes are missing; null when nobody has said so.
  BigInt? get missing => switch (total) {
    final total? when total > done => total - done,
    _ => null,
  };
}

/// Where an import ends that brought every message, but not all of the
/// pictures, voice messages and files: this phone has no space for them, the
/// other one is gone, or the user has stopped it. They may leave it at that,
/// and the page closes with true unless they try again.
class FilesLeftPage extends StatelessWidget {
  const FilesLeftPage({
    super.key,
    required this.isFromFile,
    required this.error,
    required this.missing,
    required this.onAgain,
  });

  /// Whether the rest is in a file, and not on the old phone.
  final bool isFromFile;

  /// Why it ended; null when the user has stopped it.
  final UsirError? error;

  /// About how many bytes are missing; null when nobody knows.
  final BigInt? missing;

  /// Brings what is missing.
  final VoidCallback onAgain;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    final why = switch (error) {
      null || UsirError(kind: ErrorKind.cancelled) => 'stopped',
      UsirError(code: BackupErrorCodes.filesDoNotFit) => 'noSpace',
      UsirError(kind: ErrorKind.network) => 'interrupted',
      _ => 'failed',
    };
    return PageResult(
      result: true,
      child: StepPage(
        heading: texts.backupFilesLeft,
        intro: texts.backupFilesLeftIntro(why),
        actions: [
          UsirButton(
            key: const Key('filesLeft.again'),
            label: texts.backupFilesLeftAgain,
            onPressed: onAgain,
          ),
          UsirButton(
            key: const Key('filesLeft.go'),
            label: texts.backupFilesLeftGo,
            rank: ButtonRank.secondary,
            onPressed: () => closePage(context, true),
          ),
        ],
        children: [
          if (error case final error? when why == 'failed')
            ErrorNotice(error: error),
          if (missing case final missing?)
            Section(
              children: [
                SectionRow(
                  title: texts.backupFilesLeftMissing,
                  subtitle: texts.backupFilesLeftSize(
                    byteSize(context, missing.toInt()),
                  ),
                ),
              ],
            ),
          NoticeCard(
            tone: Tone.warning,
            text: texts.backupFilesLeftText(why, isFromFile ? 'file' : 'phone'),
          ),
        ],
      ),
    );
  }
}
