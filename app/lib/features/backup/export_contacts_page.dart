// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'backup_texts.dart';
import 'l10n/backup_localizations.dart';

/// Writes the contacts and communities of the account into a text that
/// anyone can read, for the day when the account or its server is gone.
class ExportContactsPage extends StatefulWidget {
  const ExportContactsPage({super.key});

  @override
  State<ExportContactsPage> createState() => _ExportContactsPageState();
}

class _ExportContactsPageState extends State<ExportContactsPage> {
  final _export = UserAction();

  /// What is in the text that the user has saved.
  ContactsReport? _saved;

  /// Whether the user has closed the system's dialog without saving.
  bool _notKept = false;

  /// Whether there was nobody to write down.
  bool _isEmpty = false;

  @override
  void dispose() {
    _export.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final backup = CoreScope.of(context).backup();
    final system = SystemScope.of(context);
    final texts = BackupLocalizations.of(context);
    final now = clock.now();
    final name = texts.backupContactsName(fileDay(now));
    final words = ContactsWords(
      title: texts.backupContactsTitle(fullTime(context, now)),
      contacts: texts.backupContactsPeople,
      communities: texts.backupContactsCommunities,
    );
    setState(() {
      _notKept = false;
      _isEmpty = false;
    });
    var report = const ContactsReport(contacts: 0, communities: 0);
    var isKept = false;
    final went = await _export.run(() async {
      final path = await system.newFile();
      try {
        report = await backup.exportContacts(path: path, words: words);
        if (report.contacts + report.communities == 0) return;
        isKept = await system.keepFile(path, name: name);
      } finally {
        await system.deleteFile(path);
      }
    });
    if (!mounted || !went) return;
    setState(() {
      _isEmpty = report.contacts + report.communities == 0;
      _saved = isKept ? report : null;
      _notKept = !isKept && !_isEmpty;
    });
  }

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return ListenableBuilder(
      listenable: _export,
      builder: (context, _) => StepPage(
        heading: texts.backupContacts,
        intro: texts.backupContactsIntro,
        actions: [
          if (_saved == null)
            UsirButton(
              key: const Key('contacts.go'),
              label: texts.backupExportGo,
              busy: _export.running,
              onPressed: _go,
            )
          else
            UsirButton(
              key: const Key('contacts.done'),
              label: CommonLocalizations.of(context).commonDone,
              onPressed: () => closePage(context),
            ),
        ],
        children: [
          NoticeCard(
            tone: Tone.warning,
            title: texts.backupContactsOpen,
            text: texts.backupContactsOpenText,
          ),
          if (_saved case final saved?)
            NoticeCard(
              tone: Tone.success,
              text: texts.backupContactsSaved(
                saved.contacts,
                saved.communities,
              ),
              announce: true,
            ),
          if (_isEmpty)
            NoticeCard(
              tone: Tone.info,
              text: texts.backupContactsNobody,
              announce: true,
            ),
          if (_notKept)
            NoticeCard(
              tone: Tone.danger,
              text: texts.backupNotKept,
              announce: true,
            ),
          if (_export.error case final error?)
            ErrorNotice(error: error, text: backupErrorText(context, error)),
        ],
      ),
    );
  }
}
