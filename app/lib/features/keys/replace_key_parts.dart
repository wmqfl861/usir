// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/export_backup_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'key_texts.dart';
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

/// How far the phone has come with putting the new key in place. It goes on
/// with that by itself, so the user may leave. While they are here it is at it
/// at once, and does not wait for its next try.
class ReplacingKeyPage extends StatefulWidget {
  const ReplacingKeyPage({super.key, required this.task, required this.goOn});

  /// What the user waits for here.
  final UserTask task;

  /// Starts it.
  final VoidCallback goOn;

  @override
  State<ReplacingKeyPage> createState() => _ReplacingKeyPageState();
}

class _ReplacingKeyPageState extends State<ReplacingKeyPage> {
  @override
  void initState() {
    super.initState();
    if (widget.task.running) return;
    // Not while the page is being built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.goOn();
    });
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final UserTask(:error, :progress, :part) = widget.task;
    return StepPage(
      heading: texts.keysReplacing,
      intro: texts.keysReplacingText,
      actions: [
        if (error != null)
          UsirButton(
            key: const Key('replaceKey.again'),
            label: CommonLocalizations.of(context).commonRetry,
            onPressed: widget.goOn,
          ),
      ],
      children: [
        if (error != null)
          ErrorNotice(
            error: error,
            text: newKeyErrorText(context, error, isUnderWay: true),
          )
        else
          ProgressLine(
            label: switch (progress) {
              TaskProgress(stage: 'identity') => texts.keysReplacingIdentity,
              TaskProgress(stage: 'messages') => texts.keysReplacingMessages,
              _ => texts.keysReplacingSubmit,
            },
            value: part,
          ),
      ],
    );
  }
}

/// The new key is in place; what the user does after that. The app reminds
/// them of it until they have read it.
class KeyReplacedPage extends StatefulWidget {
  const KeyReplacedPage({super.key});

  @override
  State<KeyReplacedPage> createState() => _KeyReplacedPageState();
}

class _KeyReplacedPageState extends State<KeyReplacedPage> {
  final _dismiss = UserAction();

  @override
  void dispose() {
    _dismiss.dispose();
    super.dispose();
  }

  Future<void> _onRead() async {
    final security = CoreScope.of(context).security();
    final isGone = await _dismiss.run(
      () => security.dismissAlert(alert: SecurityAlert.keyReplaced),
    );
    if (isGone && mounted) closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _dismiss,
    builder: (context, _) => _page(context),
  );

  Widget _page(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplaced,
      intro: texts.keysReplacedText,
      actions: [
        UsirButton(
          key: const Key('replaceKey.done'),
          label: CommonLocalizations.of(context).commonDone,
          busy: _dismiss.running,
          onPressed: _onRead,
        ),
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
        ActionError(action: _dismiss),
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
        UsirButton(
          key: const Key('replaceKey.done'),
          label: MaterialLocalizations.of(context).okButtonLabel,
          onPressed: () => closePage(context),
        ),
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
