// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'export_backup_page.dart';
import 'l10n/backup_localizations.dart';

/// The way to a backup file on the pages that take the account or its
/// messages off this phone, for before that.
class BackupFirst extends StatelessWidget {
  const BackupFirst({super.key, required this.text});

  /// What the file is good for then.
  final String text;

  @override
  Widget build(BuildContext context) => Section(
    children: [
      SectionRow(
        key: const Key('backup.first'),
        leading: const Icon(Icons.save_alt),
        title: BackupLocalizations.of(context).backupFirst,
        subtitle: text,
        onTap: () => openPage<void>(context, const ExportBackupPage()),
      ),
    ],
  );
}
