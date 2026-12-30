// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/transfer_page.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';

/// Saves what the server has about the account as a file. Everybody may have
/// that, and here nobody has to be asked for it.
class OwnDataPage extends StatefulWidget {
  const OwnDataPage({super.key});

  @override
  State<OwnDataPage> createState() => _OwnDataPageState();
}

class _OwnDataPageState extends State<OwnDataPage> {
  final _export = UserTask();

  /// Whether it takes longer than the moment that it mostly takes, for which
  /// another page would only flicker.
  bool _isLong = false;

  /// Whether the user has the file now, or closed the system's dialog without
  /// saving it; null before the first try, and after an error.
  bool? _isKept;

  @override
  void dispose() {
    _export
      ..stop()
      ..dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final system = SystemScope.of(context);
    final day = fileDay(clock.now());
    final name = MeLocalizations.of(context).meOwnDataName(day);
    setState(() {
      _isLong = false;
      _isKept = null;
    });
    bool? isKept;
    await _export.run(() async {
      final path = await system.newFile();
      try {
        final task = await auth.exportOwnData(path: path);
        // Whoever has left the page does not want it any more, and expects no
        // dialog.
        if (!mounted) return await task.cancel();
        final moment = Timer(const Duration(seconds: 1), () {
          if (mounted) setState(() => _isLong = true);
        });
        try {
          await _export.follow(
            task.wait(),
            progress: task.progress(),
            stop: task.cancel,
          );
        } finally {
          moment.cancel();
        }
        if (mounted) isKept = await system.keepFile(path, name: name);
      } finally {
        await system.deleteFile(path);
      }
    });
    if (mounted) setState(() => _isKept = isKept);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return ListenableBuilder(
      listenable: _export,
      builder: (context, _) => _export.isUnderWay && _isLong
          ? TransferPage.ofTask(
              _export,
              heading: texts.meOwnData,
              line: ProgressLine(
                label: texts.meOwnDataComing,
                detail: switch (_export.progress?.done) {
                  null => null,
                  final done => texts.meOwnDataSoFar(
                    byteSize(context, done.toInt()),
                  ),
                },
              ),
            )
          : _before(context, texts),
    );
  }

  /// What is in the file, and what became of it.
  Widget _before(BuildContext context, MeLocalizations texts) => StepPage(
    heading: texts.meOwnData,
    intro: texts.meOwnDataIntro,
    actions: [
      if (_isKept == true)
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
      ?switch (_isKept) {
        true => NoticeCard(
          tone: Tone.success,
          text: texts.meOwnDataSaved,
          announce: true,
        ),
        false => NoticeCard(
          tone: Tone.danger,
          text: BackupLocalizations.of(context).backupNotKept,
          announce: true,
        ),
        null => null,
      },
      if (_export.error case final error?)
        ErrorNotice(
          error: error,
          text: error.kind == ErrorKind.unsupported ? texts.meOwnDataOld : null,
        ),
    ],
  );
}
