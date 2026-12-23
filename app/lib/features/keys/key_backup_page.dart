// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'key_file_page.dart';
import 'key_setup.dart';
import 'key_words_page.dart';
import 'l10n/keys_localizations.dart';

/// What a backup of a new key is worth to whoever gets hold of it, and the
/// ways to make one.
class KeyBackupPage extends StatelessWidget {
  const KeyBackupPage({super.key, required this.setup});

  /// The key.
  final KeySetup setup;

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: setup.replaces
          ? texts.keysReplaceBackupHeading
          : texts.keysBackupHeading,
      intro: setup.replaces
          ? texts.keysReplaceBackupIntro
          : texts.keysBackupIntro,
      actions: [
        UsirButton(
          key: const Key('keys.words'),
          label: texts.keysBackupWords,
          onPressed: () => openPage<void>(context, KeyWordsPage(setup: setup)),
        ),
        UsirButton(
          key: const Key('keys.file'),
          label: texts.keysBackupFile,
          rank: ButtonRank.secondary,
          onPressed: () =>
              openPage<void>(context, KeyFilePage(job: setup.file)),
        ),
      ],
      children: [
        NoticeCard(
          tone: Tone.warning,
          title: texts.keysBackupRiskTitle,
          text: texts.keysBackupRisk,
        ),
      ],
    );
  }
}
