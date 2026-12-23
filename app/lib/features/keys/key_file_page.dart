// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/new_password.dart';
import '../common/common.dart';
import 'key_file_check_page.dart';
import 'key_file_job.dart';
import 'l10n/keys_localizations.dart';

/// Writes a key file with a password of the user, and hands it to wherever
/// they want to keep it. From here they go to [KeyFileCheckPage], and when
/// that closes with true, this page does so, too.
class KeyFilePage extends StatefulWidget {
  const KeyFilePage({super.key, required this.job});

  /// The file.
  final KeyFileJob job;

  @override
  State<KeyFilePage> createState() => _KeyFilePageState();
}

class _KeyFilePageState extends State<KeyFilePage> {
  final _save = UserAction();
  NewPassword? _password;

  /// Whether the user has closed the system's dialog without saving.
  bool _notKept = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The next page asks for all of it.
    _password ??= NewPassword(
      CoreScope.of(context).security(),
      asksBack: false,
    );
  }

  @override
  void dispose() {
    _save.dispose();
    _password?.dispose();
    super.dispose();
  }

  Future<void> _go(String password) async {
    final system = SystemScope.of(context);
    // The day tells several files apart; whose they are stays out of it.
    final name = KeysLocalizations.of(context)
        .keysFileName(DateFormat('yyyy-MM-dd', 'en').format(clock.now()));
    setState(() => _notKept = false);
    var kept = false;
    final saved = await _save.run(() async {
      final path = await system.newFile();
      try {
        await widget.job.save(path: path, password: password);
        kept = await system.keepFile(path, name: name);
      } finally {
        await system.deleteFile(path);
      }
    });
    if (!mounted || !saved) return;
    if (kept) return _check();
    setState(() => _notKept = true);
  }

  Future<void> _check() async {
    final isDone = await openPage<bool>(
      context,
      KeyFileCheckPage(job: widget.job, isNew: true),
    );
    if (isDone == true && mounted) closePage(context, true);
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final password = _password!;
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_save, password]),
        builder: (context, _) {
          final value = password.value;
          return StepPage(
            heading: texts.keysFileHeading,
            intro: texts.keysFileIntro,
            actions: [
              UsirButton(
                key: const Key('keyFile.save'),
                label: texts.keysFileSave,
                busy: _save.running,
                onPressed: value == null ? null : () => _go(value),
              ),
              UsirButton(
                key: const Key('keyFile.saved'),
                label: texts.keysFileSaved,
                rank: ButtonRank.plain,
                onPressed: _save.running ? null : _check,
              ),
            ],
            children: [
              NewPasswordFields(password: password, enabled: !_save.running),
              NoticeCard(
                tone: Tone.warning,
                title: texts.keysFileApartTitle,
                text: texts.keysFileApart,
              ),
              if (_notKept)
                NoticeCard(
                  tone: Tone.danger,
                  text: texts.keysFileNotKept,
                  announce: true,
                ),
              ActionError(action: _save, describe: backupErrorText),
            ],
          );
        },
      ),
    );
  }
}
