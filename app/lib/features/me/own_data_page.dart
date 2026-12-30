// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';

/// What became of the file.
enum _File {
  saved,

  /// The user closed the system's dialog.
  notSaved,

  /// The server is too old to give one.
  none,
}

/// Saves what the server has about the account as a file. Everybody may have
/// that, and here nobody has to be asked for it.
class OwnDataPage extends StatefulWidget {
  const OwnDataPage({super.key});

  @override
  State<OwnDataPage> createState() => _OwnDataPageState();
}

class _OwnDataPageState extends State<OwnDataPage> {
  final _export = UserAction();

  /// Null before the first try, and after an error.
  _File? _file;

  @override
  void dispose() {
    _export.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final system = SystemScope.of(context);
    final day = fileDay(clock.now());
    final name = MeLocalizations.of(context).meOwnDataName(day);
    setState(() => _file = null);
    _File? file;
    await _export.run(() async {
      final path = await system.newFile();
      try {
        final has = await auth.exportOwnData(path: path);
        // That can take minutes. Whoever has left the page meanwhile does not
        // expect a dialog.
        if (!mounted) return;
        file = switch (has) {
          false => _File.none,
          true when await system.keepFile(path, name: name) => _File.saved,
          true => _File.notSaved,
        };
      } finally {
        await system.deleteFile(path);
      }
    });
    if (mounted) setState(() => _file = file);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return ListenableBuilder(
      listenable: _export,
      builder: (context, _) => StepPage(
        heading: texts.meOwnData,
        intro: texts.meOwnDataIntro,
        actions: [
          if (_file == _File.saved)
            UsirButton(
              key: const Key('ownData.done'),
              label: CommonLocalizations.of(context).commonDone,
              onPressed: () => closePage(context),
            )
          else
            UsirButton(
              key: const Key('ownData.go'),
              label: texts.meOwnDataGo,
              busy: _export.running,
              onPressed: _go,
            ),
        ],
        children: [
          Section(
            title: texts.meOwnDataIn,
            children: [
              SectionRow(
                leading: const Icon(Icons.badge_outlined),
                title: texts.meOwnDataAccount,
                subtitle: texts.meOwnDataAccountText,
              ),
              SectionRow(
                leading: const Icon(Icons.forum_outlined),
                title: texts.meOwnDataPeople,
                subtitle: texts.meOwnDataPeopleText,
              ),
              SectionRow(
                leading: const Icon(Icons.outbox_outlined),
                title: texts.meOwnDataSent,
                subtitle: texts.meOwnDataSentText,
              ),
              SectionRow(
                leading: const Icon(Icons.lock_outline),
                title: texts.meOwnDataNot,
                subtitle: texts.meOwnDataNotText,
              ),
            ],
          ),
          NoticeCard(
            tone: Tone.warning,
            title: texts.meOwnDataOpen,
            text: texts.meOwnDataOpenText,
          ),
          ?switch (_file) {
            _File.saved => NoticeCard(
              tone: Tone.success,
              text: texts.meOwnDataSaved,
              announce: true,
            ),
            _File.notSaved => NoticeCard(
              tone: Tone.danger,
              text: BackupLocalizations.of(context).backupNotKept,
              announce: true,
            ),
            _File.none => NoticeCard(
              tone: Tone.warning,
              text: texts.meOwnDataOld,
              announce: true,
            ),
            null => null,
          },
          if (_export.error case final error?) ErrorNotice(error: error),
        ],
      ),
    );
  }
}
