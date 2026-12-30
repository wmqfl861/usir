// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import 'code_page.dart';
import 'forgotten_guard_page.dart';
import 'l10n/account_localizations.dart';
import 'login_draft.dart';
import 'login_texts.dart';

/// Asks for the code of a login ([AuthApi.sendLoginCode]), and logs in or
/// signs up with it. The app also starts with this page when it was closed
/// while the user looked for the code ([AuthApi.loginUnderWay]).
class LogInCodePage extends StatelessWidget {
  const LogInCodePage({
    super.key,
    required this.server,
    required this.to,
    required this.inviteCode,
    required this.sent,
    required ValueChanged<LoggedIn> this.onLoggedIn,
  });

  /// The account that was on this phone logs in again.
  const LogInCodePage.again({
    super.key,
    required this.server,
    required this.to,
    required this.sent,
  }) : inviteCode = null,
       onLoggedIn = null;

  /// The name of the server.
  final String server;

  /// Where the code went.
  final CodeAddress to;

  /// The invite code that went along.
  final String? inviteCode;

  /// What there is to say about the code.
  final CodeSent sent;

  /// Takes what the login ended with ([LoginDraft.onLoggedIn]); null for
  /// [LogInCodePage.again].
  final ValueChanged<LoggedIn>? onLoggedIn;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    final onLoggedIn = this.onLoggedIn;
    final (method, address) = switch (to) {
      CodeAddress_Email(:final address) => (LoginMethod.email, address),
      CodeAddress_Phone(:final number) => (LoginMethod.phone, number),
    };
    return CodePage(
      method: method,
      address: address,
      sent: sent,
      send: () =>
          auth.sendLoginCode(server: server, to: to, inviteCode: inviteCode),
      action: texts.accountLogIn,
      submit: (code, loginGuard) async {
        final outcome = await auth.logInWithCode(
          code: code,
          loginGuard: loginGuard,
        );
        onLoggedIn?.call(LoggedIn(outcome));
      },
      describe: onLoggedIn == null
          ? (context, error) => logInAgainErrorText(context, error, method)
          : null,
      onGuardForgotten: () =>
          openPage<void>(context, ForgottenGuardPage(server: server)),
    );
  }
}
