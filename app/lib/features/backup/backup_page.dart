// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../moving/bring_over_page.dart';
import '../moving/l10n/moving_localizations.dart';
import '../moving/send_page.dart';
import 'backup_file_page.dart';
import 'export_backup_page.dart';
import 'export_contacts_page.dart';
import 'l10n/backup_localizations.dart';

/// Everything that takes the messages of the account out of this phone, or
/// brings them in.
class BackupPage extends StatelessWidget {
  const BackupPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    final movingTexts = MovingLocalizations.of(context);
    return ReadOnlyValue(
      builder: (context, readOnly) => UsirPage(
        title: texts.backupTitle,
        children: [
          Section(
            title: texts.backupFiles,
            footer: texts.backupFilesText,
            children: [
              SectionRow(
                key: const Key('backup.export'),
                leading: const Icon(Icons.save_alt),
                title: texts.backupExport,
                onTap: () => openPage<void>(context, const ExportBackupPage()),
              ),
              SectionRow(
                key: const Key('backup.open'),
                leading: const Icon(Icons.folder_open_outlined),
                title: texts.backupOpen,
                subtitle: readOnly
                    ? texts.backupOpenReadText
                    : texts.backupOpenRowText,
                onTap: () => openPage<void>(context, const OpenBackupPage()),
              ),
            ],
          ),
          // Without a login nothing can come from elsewhere.
          if (!readOnly)
            Section(
              title: movingTexts.movingPhones,
              footer: movingTexts.movingPhonesText,
              children: [
                SectionRow(
                  key: const Key('backup.send'),
                  leading: const Icon(Icons.phonelink_ring_outlined),
                  title: movingTexts.movingSend,
                  subtitle: movingTexts.movingSendText,
                  onTap: () =>
                      openPage<void>(context, const SendPage(), modal: true),
                ),
                SectionRow(
                  key: const Key('backup.bringOver'),
                  leading: const Icon(Icons.move_down),
                  title: movingTexts.movingTitle,
                  subtitle: texts.backupBringOver,
                  onTap: () => openPage<void>(context, const BringOverPage()),
                ),
              ],
            ),
          Section(
            title: texts.backupLists,
            children: [
              SectionRow(
                key: const Key('backup.contacts'),
                leading: const Icon(Icons.contacts_outlined),
                title: texts.backupContacts,
                subtitle: texts.backupContactsRowText,
                onTap: () =>
                    openPage<void>(context, const ExportContactsPage()),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
