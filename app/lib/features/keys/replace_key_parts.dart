// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/export_backup_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'l10n/keys_localizations.dart';

/// What replacing the key of an account does, and what it cannot do.
class ReplaceKeyEffects extends StatelessWidget {
  const ReplaceKeyEffects({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return Column(
      spacing: Gaps.xl,
      children: [
        Section(
          title: texts.keysReplaceAfter,
          children: [
            SectionRow(
              leading: const Icon(Icons.key_off_outlined),
              title: texts.keysReplaceOld,
              subtitle: texts.keysReplaceOldText,
            ),
            SectionRow(
              leading: const Icon(Icons.logout),
              title: texts.keysReplacePhones,
              subtitle: texts.keysReplacePhonesText,
            ),
            SectionRow(
              leading: const Icon(Icons.people_outline),
              title: texts.keysReplaceContacts,
              subtitle: texts.keysReplaceContactsText,
            ),
          ],
        ),
        Section(
          title: texts.keysReplaceLimits,
          children: [
            SectionRow(
              leading: const Icon(Icons.person_off_outlined),
              title: texts.keysReplaceTaken,
              subtitle: texts.keysReplaceTakenText,
            ),
            SectionRow(
              leading: const Icon(Icons.dns_outlined),
              title: texts.keysReplaceElsewhere,
              subtitle: texts.keysReplaceElsewhereText,
            ),
            SectionRow(
              leading: const Icon(Icons.person_search_outlined),
              title: texts.keysReplaceAltered,
              subtitle: texts.keysReplaceAlteredText,
            ),
          ],
        ),
      ],
    );
  }
}

/// How far [task] has come with putting the new key in place. The user stays
/// here or stops it.
class ReplacingKeyPage extends StatelessWidget {
  const ReplacingKeyPage({super.key, required this.task});

  /// The task, which runs.
  final UserTask task;

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return PopScope(
      canPop: false,
      child: StepPage(
        canLeave: false,
        heading: texts.keysReplacing,
        intro: texts.keysReplacingText,
        actions: [
          UsirButton(
            key: const Key('replaceKey.pause'),
            label: texts.keysReplacePause,
            rank: ButtonRank.secondary,
            onPressed: task.canStop ? task.stop : null,
          ),
        ],
        children: [
          ProgressLine(
            label: switch (task.progress) {
              TaskProgress(stage: 'identity') => texts.keysReplacingIdentity,
              TaskProgress(stage: 'messages') => texts.keysReplacingMessages,
              _ => texts.keysReplacingSubmit,
            },
            value: task.part,
          ),
        ],
      ),
    );
  }
}

/// The new key is in place; what the user does after that.
class KeyReplacedPage extends StatelessWidget {
  const KeyReplacedPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplaced,
      intro: texts.keysReplacedText,
      actions: [
        _CloseButton(label: CommonLocalizations.of(context).commonDone),
      ],
      children: [
        Section(
          title: texts.keysReplacedNext,
          children: [
            SectionRow(
              leading: const Icon(Icons.delete_outline),
              title: texts.keysReplacedOld,
              subtitle: texts.keysReplacedOldText,
            ),
            SectionRow(
              key: const Key('replaceKey.export'),
              leading: const Icon(Icons.save_alt),
              title: texts.keysReplacedFile,
              subtitle: texts.keysReplacedFileText,
              onTap: () => openPage<void>(context, const ExportBackupPage()),
            ),
            SectionRow(
              leading: const Icon(Icons.qr_code_scanner),
              title: texts.keysReplacedContacts,
              subtitle: texts.keysReplacedContactsText,
            ),
          ],
        ),
      ],
    );
  }
}

/// Somebody else was first to replace the key, and has the account now.
class AccountTakenPage extends StatelessWidget {
  const AccountTakenPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplaceConflict,
      intro: texts.keysReplaceConflictText,
      actions: [
        _CloseButton(label: MaterialLocalizations.of(context).okButtonLabel),
        UsirButton(
          key: const Key('replaceKey.export'),
          label: BackupLocalizations.of(context).backupExport,
          rank: ButtonRank.secondary,
          onPressed: () => openPage<void>(context, const ExportBackupPage()),
        ),
      ],
      children: [
        NoticeCard(
          title: texts.keysReplaceConflictYou,
          text: texts.keysReplaceConflictYouText,
        ),
      ],
    );
  }
}

class _CloseButton extends StatelessWidget {
  const _CloseButton({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) => UsirButton(
    key: const Key('replaceKey.done'),
    label: label,
    onPressed: () => closePage(context),
  );
}
