// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../account/human_check.dart';
import '../account/invite_code_field.dart';
import '../account/l10n/account_localizations.dart';
import '../account/login_draft.dart';
import '../common/common.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// Registers the key that waits on this phone, whose backup has been
/// checked. The app closes the page once the account is there.
class KeyRegisterPage extends StatefulWidget {
  const KeyRegisterPage({super.key, required this.draft});

  /// The login, on the server that the key is for.
  final LoginDraft draft;

  @override
  State<KeyRegisterPage> createState() => _KeyRegisterPageState();
}

class _KeyRegisterPageState extends State<KeyRegisterPage> {
  final _register = UserAction();
  bool _registered = false;
  HumanCheck? _humanCheck;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _humanCheck ??= HumanCheck(
      CoreScope.of(context),
      server: widget.draft.server.serverName,
      method: LoginMethod.key,
    );
  }

  @override
  void dispose() {
    _register.dispose();
    _humanCheck?.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final registered = await _register.run(
      () => auth.registerKeyIdentity(inviteCode: widget.draft.givenInviteCode),
    );
    if (mounted) setState(() => _registered = registered);
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final draft = widget.draft;
    final server = draft.server;
    return ListenableBuilder(
      listenable: Listenable.merge([_register, _humanCheck, draft.inviteCode]),
      builder: (context, _) {
        final busy = _register.running || _registered;
        final lacksCode =
            draft.asksForInviteCode && draft.givenInviteCode == null;
        return StepPage(
          heading: texts.keysRegisterHeading,
          intro: texts.keysRegisterIntro(server.serverName),
          actions: [
            UsirButton(
              key: const Key('keys.register'),
              label: texts.keysRegister,
              busy: busy,
              onPressed: lacksCode ? null : _go,
            ),
          ],
          children: [
            NoticeCard(text: texts.keysRegisterKeep),
            if (draft.asksForInviteCode)
              InviteCodeField(
                server: server.serverName,
                code: draft.inviteCode,
                enabled: !busy,
                onChanged: _register.clear,
              ),
            if (_register.error case final error?)
              ErrorNotice(
                error: error,
                text: keyErrorText(
                  context,
                  error,
                  server: server.serverName,
                  registers: true,
                ),
              ),
            if (_humanCheck?.done case final done? when _register.running)
              ProgressLine(
                label: AccountLocalizations.of(context).accountHumanCheck,
                value: done,
              ),
          ],
        );
      },
    );
  }
}
