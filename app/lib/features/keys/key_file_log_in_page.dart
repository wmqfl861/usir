// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../account/l10n/account_localizations.dart';
import '../backup/open_file_page.dart';
import '../common/common.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// Opens a key file, or a backup file of a key identity, to log in with it.
/// Whose it is comes on the next page, [KeyFileAccountPage].
class KeyFileLogInPage extends StatelessWidget {
  const KeyFileLogInPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return OpenFilePage(
      heading: texts.keysFileLogInHeading,
      intro: texts.keysFileLogInIntro,
      next: (file) => KeyFileAccountPage(file: file),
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
  late final _info = widget.file.info();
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
    final info = _info;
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
