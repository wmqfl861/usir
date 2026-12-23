// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../account/l10n/account_localizations.dart';
import '../backup/backup_texts.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/picked_file.dart';
import '../common/common.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// Opens a key file, or a backup file of a key identity, to log in with it.
/// Whose it is comes on the next page, [KeyFileAccountPage].
class KeyFileLogInPage extends StatefulWidget {
  const KeyFileLogInPage({super.key});

  @override
  State<KeyFileLogInPage> createState() => _KeyFileLogInPageState();
}

class _KeyFileLogInPageState extends State<KeyFileLogInPage> {
  final _open = UserAction();
  final _password = TextEditingController();
  PickedFile? _file;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _file ??= PickedFile(SystemScope.of(context));
  }

  @override
  void dispose() {
    _open.dispose();
    _password.dispose();
    _file?.dispose();
    super.dispose();
  }

  Future<void> _go(String path) async {
    final backup = CoreScope.of(context).backup();
    BackupFile? opened;
    await _open.run(
      () async => opened = await backup.openBackup(
        path: path,
        password: _password.text,
      ),
    );
    final file = opened;
    if (file == null || !mounted) return;
    await openPage<void>(context, KeyFileAccountPage(file: file));
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final file = _file!;
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_open, _password, file]),
        builder: (context, _) {
          final path = file.path;
          return StepPage(
            heading: texts.keysFileLogInHeading,
            intro: texts.keysFileLogInIntro,
            actions: [
              UsirButton(
                key: const Key('keyFile.open'),
                label: texts.keysFileOpen,
                busy: _open.running,
                onPressed: path == null || _password.text.isEmpty
                    ? null
                    : () => _go(path),
              ),
            ],
            children: [
              FileField(
                key: const Key('keyFile.pick'),
                file: file,
                enabled: !_open.running,
                onChanged: _open.clear,
              ),
              SecretField(
                key: const Key('keyFile.password'),
                controller: _password,
                label: BackupLocalizations.of(context).backupPassword,
                enabled: !_open.running,
                onChanged: (_) => _open.clear(),
              ),
              ActionError(action: _open, describe: backupErrorText),
            ],
          );
        },
      ),
    );
  }
}

/// Whose account an open file is of, before logging in with it: whoever
/// writes a file chooses its password, so that it opens proves nothing.
class KeyFileAccountPage extends StatefulWidget {
  const KeyFileAccountPage({super.key, required this.file});

  /// The file, open.
  final BackupFile file;

  @override
  State<KeyFileAccountPage> createState() => _KeyFileAccountPageState();
}

class _KeyFileAccountPageState extends State<KeyFileAccountPage> {
  final _logIn = UserAction();
  bool _loggedIn = false;

  @override
  void dispose() {
    _logIn.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final loggedIn = await _logIn.run(widget.file.logIn);
    if (mounted) setState(() => _loggedIn = loggedIn);
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final info = widget.file.info();
    final server = serverOfAccount(info.userId);
    return ListenableBuilder(
      listenable: _logIn,
      builder: (context, _) => StepPage(
        heading: info.canLogIn
            ? texts.keysFileAccountHeading
            : texts.keysFileNoKeyHeading,
        actions: [
          if (info.canLogIn)
            UsirButton(
              key: const Key('keyFile.logIn'),
              label: AccountLocalizations.of(context).accountLogIn,
              busy: _logIn.running || _loggedIn,
              onPressed: _go,
            ),
        ],
        children: [
          Section(
            children: [
              SectionRow(title: texts.keysFileAccount, subtitle: info.userId),
              SectionRow(title: texts.keysFileServer, subtitle: server),
              SectionRow(
                title: texts.keysFileTime,
                subtitle: fullTime(
                  context,
                  DateTime.fromMillisecondsSinceEpoch(info.createdAtMs),
                ),
              ),
            ],
          ),
          if (info.canLogIn)
            NoticeCard(
              tone: Tone.warning,
              title: texts.keysFileForeignTitle,
              text: texts.keysFileForeign,
            )
          else
            NoticeCard(text: texts.keysFileNoKey),
          ActionError(
            action: _logIn,
            describe: (context, error) =>
                keyErrorText(context, error, server: server),
          ),
        ],
      ),
    );
  }
}
