// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/human_check.dart';
import '../account/login_draft.dart';
import '../common/common.dart';
import 'key_backup_page.dart';
import 'key_register_page.dart';
import 'key_setup.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// The three risks of a key identity, each of which the user ticks before
/// the key is made.
class KeyRisksPage extends StatefulWidget {
  const KeyRisksPage({super.key, required this.draft});

  /// The login.
  final LoginDraft draft;

  @override
  State<KeyRisksPage> createState() => _KeyRisksPageState();
}

class _KeyRisksPageState extends State<KeyRisksPage> {
  static const _risks = 3;

  final _ticked = List.filled(_risks, false);
  final _create = UserAction();
  HumanCheck? _humanCheck;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // It takes longest for a key identity, and is done by the time the
    // backup is.
    _humanCheck ??= HumanCheck(
      CoreScope.of(context),
      server: widget.draft.server.serverName,
      method: LoginMethod.key,
    );
  }

  @override
  void dispose() {
    _create.dispose();
    _humanCheck?.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final draft = widget.draft;
    final language = wordLanguage(context);
    late NewKey key;
    final made = await _create.run(
      () async => key = await auth.createKeyIdentity(
        server: draft.server.serverName,
        language: language,
      ),
    );
    if (!made || !mounted) return;
    await replacePageOf<void>(
      context,
      KeyBackupPage(setup: newAccountSetup(auth, draft, key)),
      overFirst: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return ListenableBuilder(
      listenable: _create,
      builder: (context, _) => StepPage(
        heading: texts.keysRisksHeading,
        intro: texts.keysRisksIntro,
        actions: [
          UsirButton(
            key: const Key('keys.create'),
            label: texts.keysCreate,
            busy: _create.running,
            onPressed: _ticked.contains(false) ? null : _go,
          ),
        ],
        children: [
          Section(
            children: [
              for (final (index, risk) in [
                texts.keysRiskServer,
                texts.keysRiskBackup,
                texts.keysRiskMakers,
              ].indexed)
                CheckRow(
                  key: Key('keys.risk.$index'),
                  title: risk,
                  value: _ticked[index],
                  onChanged: _create.running
                      ? null
                      : (ticked) => setState(() => _ticked[index] = ticked),
                ),
            ],
          ),
          if (_create.error case final error?)
            ErrorNotice(
              error: error,
              text: keyErrorText(
                context,
                error,
                server: widget.draft.server.serverName,
                registers: true,
              ),
            ),
        ],
      ),
    );
  }
}

/// The way of [key] from its backup to a new account on the server of
/// [draft].
KeySetup newAccountSetup(AuthApi auth, LoginDraft draft, NewKey key) =>
    KeySetup(
      key: key,
      makeAnother: (language) async {
        await auth.discardKeyIdentity();
        return auth.createKeyIdentity(
          server: draft.server.serverName,
          language: language,
        );
      },
      onBackedUp: (context) => replacePageOf<void>(
        context,
        KeyRegisterPage(draft: draft),
        overFirst: true,
      ),
    );
