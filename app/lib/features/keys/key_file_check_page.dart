// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/picked_file.dart';
import '../common/common.dart';
import 'key_file_job.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// Reads a key file from where the user has put it, with the password
/// typed for it: only that shows that they have both.
class KeyFileCheckPage extends StatefulWidget {
  const KeyFileCheckPage({
    super.key,
    required this.job,
    required this.isNew,
    this.canSave = true,
  });

  /// The file.
  final KeyFileJob job;

  /// Whether the user has just saved it, on the page before this one.
  final bool isNew;

  /// Whether this phone can still make a backup, for whoever does not find a
  /// good one.
  final bool canSave;

  @override
  State<KeyFileCheckPage> createState() => _KeyFileCheckPageState();
}

class _KeyFileCheckPageState extends State<KeyFileCheckPage> {
  /// More bytes than any key file has: they have a few thousand.
  static const _limit = 1 << 20;

  final _check = UserAction();
  final _password = TextEditingController();
  PickedFile? _file;

  /// Whose key the last file held.
  KeyBackupCheck? _found;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _file ??= PickedFile(SystemScope.of(context), limit: _limit);
  }

  @override
  void dispose() {
    _check.dispose();
    _password.dispose();
    _file?.dispose();
    super.dispose();
  }

  void _forget() {
    _check.clear();
    setState(() => _found = null);
  }

  Future<void> _go(String path) async {
    _forget();
    KeyBackupCheck? found;
    await _check.run(
      () async =>
          found = await widget.job.check(path: path, password: _password.text),
    );
    if (!mounted) return;
    setState(() => _found = found);
    if (found case final found? when isGoodBackup(found)) {
      widget.job.onChecked(context, found);
    }
  }

  /// What is wrong with the file that was read.
  String? _problem(KeysLocalizations texts) => badBackupText(
    texts,
    _found,
    other: widget.isNew ? texts.keysFileOther : texts.keysBackupOtherFile,
    canSave: widget.canSave && !widget.isNew,
  );

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final file = _file!;
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_check, _password, file]),
        builder: (context, _) {
          final path = file.path;
          return StepPage(
            heading: texts.keysFileCheckHeading,
            intro: widget.isNew
                ? texts.keysFileCheckIntro
                : texts.keysCheckFileIntro,
            actions: [
              UsirButton(
                key: const Key('keyFile.check'),
                label: texts.keysQuizCheck,
                busy: _check.running,
                onPressed: path == null || _password.text.isEmpty
                    ? null
                    : () => _go(path),
              ),
            ],
            children: [
              FileField(
                key: const Key('keyFile.pick'),
                file: file,
                enabled: !_check.running,
                onChanged: _forget,
              ),
              SecretField(
                key: const Key('keyFile.password'),
                controller: _password,
                label: BackupLocalizations.of(context).backupPassword,
                enabled: !_check.running,
                onChanged: (_) => _forget(),
              ),
              if (_problem(texts) case final problem?)
                NoticeCard(tone: Tone.danger, text: problem, announce: true),
              ActionError(action: _check, describe: backupErrorText),
            ],
          );
        },
      ),
    );
  }
}
