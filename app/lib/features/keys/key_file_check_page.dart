// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/picked_file.dart';
import '../common/common.dart';
import 'key_file_job.dart';
import 'l10n/keys_localizations.dart';

/// Reads a key file back from where the user has put it, with the password
/// typed once more: only that shows that they have both.
class KeyFileCheckPage extends StatefulWidget {
  const KeyFileCheckPage({super.key, required this.job});

  /// The file.
  final KeyFileJob job;

  @override
  State<KeyFileCheckPage> createState() => _KeyFileCheckPageState();
}

class _KeyFileCheckPageState extends State<KeyFileCheckPage> {
  /// More bytes than any key file has: they have a few thousand.
  static const _limit = 1 << 20;

  final _check = UserAction();
  final _password = TextEditingController();
  PickedFile? _file;

  /// Whether the file that was read holds another key.
  bool _isOther = false;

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
    if (_isOther) setState(() => _isOther = false);
  }

  Future<void> _go(String path) async {
    _forget();
    var isIt = false;
    final read = await _check.run(
      () async =>
          isIt = await widget.job.check(path: path, password: _password.text),
    );
    if (!read || !mounted) return;
    if (isIt) return widget.job.onChecked(context);
    setState(() => _isOther = true);
  }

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
            intro: texts.keysFileCheckIntro,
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
              if (_isOther)
                NoticeCard(
                  tone: Tone.danger,
                  text: texts.keysFileOther,
                  announce: true,
                ),
              ActionError(action: _check, describe: backupErrorText),
            ],
          );
        },
      ),
    );
  }
}
