// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../account/invite_code_field.dart';
import '../account/login_draft.dart';
import '../common/common.dart';
import 'key_log_in_page.dart';
import 'key_risks_page.dart';
import 'l10n/keys_localizations.dart';

/// What a key identity is, and the two ways on from here: a new one, or one
/// that the user has. Unlike with an email address the two are not the
/// same, since nobody signs up with words that they have typed.
class KeyPage extends StatelessWidget {
  const KeyPage({super.key, required this.draft});

  /// The login.
  final LoginDraft draft;

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final server = draft.server;
    final takesNew = server.signUpMethods.contains(LoginMethod.key);
    final asksForCode = takesNew && draft.asksForInviteCode;
    return ListenableBuilder(
      listenable: Listenable.merge([draft.inviteCode]),
      builder: (context, _) => StepPage(
        heading: texts.keysHeading,
        intro: texts.keysIntro,
        actions: [
          if (takesNew)
            UsirButton(
              key: const Key('keys.new'),
              label: texts.keysNew,
              // It would come up at the very end otherwise, after the backup.
              onPressed: asksForCode && draft.givenInviteCode == null
                  ? null
                  : () => openPage<void>(context, KeyRisksPage(draft: draft)),
            ),
          UsirButton(
            key: const Key('keys.logIn'),
            label: texts.keysLogIn,
            rank: takesNew ? ButtonRank.secondary : ButtonRank.primary,
            onPressed: () =>
                openPage<void>(context, KeyLogInPage(draft: draft)),
          ),
        ],
        children: [
          if (!takesNew) NoticeCard(text: texts.keysNoNew),
          if (asksForCode)
            InviteCodeField(server: server.serverName, code: draft.inviteCode),
        ],
      ),
    );
  }
}
