// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../account/l10n/account_localizations.dart';
import '../account/login_draft.dart';
import '../common/common.dart';
import 'key_file_log_in_page.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';
import 'mnemonic_field.dart';

/// Logs in to a key identity with its 12 words. Words that no account has
/// are never registered: those of a wallet look the same.
class KeyLogInPage extends StatefulWidget {
  const KeyLogInPage({super.key, required this.draft});

  /// The login.
  final LoginDraft draft;

  @override
  State<KeyLogInPage> createState() => _KeyLogInPageState();
}

class _KeyLogInPageState extends State<KeyLogInPage> {
  final _words = TextEditingController();
  final _logIn = UserAction();
  bool _loggedIn = false;

  @override
  void dispose() {
    _words.dispose();
    _logIn.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final loggedIn = await _logIn.run(
      () => auth.logInWithMnemonic(
        server: widget.draft.server.serverName,
        mnemonic: _words.text,
      ),
    );
    if (loggedIn) {
      widget.draft.onLoggedIn(const LoggedIn(LoginOutcome.existingAccount));
    }
    if (mounted) setState(() => _loggedIn = loggedIn);
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_words, _logIn]),
        builder: (context, _) {
          final busy = _logIn.running || _loggedIn;
          return StepPage(
            heading: texts.keysLogInHeading,
            intro: texts.keysLogInIntro,
            actions: [
              UsirButton(
                key: const Key('keys.logInWithWords'),
                label: AccountLocalizations.of(context).accountLogIn,
                busy: busy,
                onPressed: auth.checkMnemonic(text: _words.text).problem == null
                    ? _go
                    : null,
              ),
              UsirButton(
                key: const Key('keys.logInWithFile'),
                label: texts.keysFileInstead,
                rank: ButtonRank.plain,
                onPressed: busy
                    ? null
                    : () => openPage<void>(
                        context,
                        KeyFileLogInPage(onLoggedIn: widget.draft.onLoggedIn),
                      ),
              ),
            ],
            children: [
              MnemonicField(
                key: const Key('keys.mnemonic'),
                controller: _words,
                enabled: !busy,
                onChanged: _logIn.clear,
              ),
              if (_logIn.error case final error?)
                ErrorNotice(
                  error: error,
                  text: keyErrorText(
                    context,
                    error,
                    server: widget.draft.server.serverName,
                  ),
                ),
              NoticeCard(tone: Tone.warning, text: texts.keysWallet),
            ],
          );
        },
      ),
    );
  }
}
