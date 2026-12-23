// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'account_backup.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';
import 'mnemonic_field.dart';

/// Reads the 12 words that the user has written down, to see whether they
/// are the backup of the key identity on this phone.
class KeyWordsCheckPage extends StatefulWidget {
  const KeyWordsCheckPage({super.key, this.canSave = true});

  /// Whether this phone can still make a backup, for whoever does not find a
  /// good one.
  final bool canSave;

  @override
  State<KeyWordsCheckPage> createState() => _KeyWordsCheckPageState();
}

class _KeyWordsCheckPageState extends State<KeyWordsCheckPage> {
  final _words = TextEditingController();
  final _check = UserAction();

  /// Whose key the last words were.
  KeyBackupCheck? _found;

  @override
  void dispose() {
    _words.dispose();
    _check.dispose();
    super.dispose();
  }

  void _forget() {
    _check.clear();
    setState(() => _found = null);
  }

  Future<void> _go() async {
    _forget();
    final security = CoreScope.of(context).security();
    KeyBackupCheck? found;
    await _check.run(
      () async =>
          found = await security.checkMnemonicBackup(mnemonic: _words.text),
    );
    if (!mounted) return;
    setState(() => _found = found);
    if (found case final found? when isGoodBackup(found)) {
      await tellGoodBackup(context, found);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_words, _check]),
        builder: (context, _) => StepPage(
          heading: texts.keysCheckWordsHeading,
          intro: texts.keysCheckWordsIntro,
          actions: [
            UsirButton(
              key: const Key('keys.checkWords'),
              label: texts.keysQuizCheck,
              busy: _check.running,
              onPressed: auth.checkMnemonic(text: _words.text).problem == null
                  ? _go
                  : null,
            ),
          ],
          children: [
            MnemonicField(
              key: const Key('keys.mnemonic'),
              controller: _words,
              enabled: !_check.running,
              onChanged: _forget,
            ),
            if (_problem(texts) case final problem?)
              NoticeCard(tone: Tone.danger, text: problem, announce: true),
            if (_check.error case final error?)
              ErrorNotice(
                error: error,
                text: keyErrorText(context, error, server: null),
              ),
            NoticeCard(tone: Tone.warning, text: texts.keysCheckWallet),
          ],
        ),
      ),
    );
  }

  /// What is wrong with the last words.
  String? _problem(KeysLocalizations texts) => badBackupText(
    texts,
    _found,
    other: texts.keysBackupOtherWords,
    canSave: widget.canSave,
  );
}
