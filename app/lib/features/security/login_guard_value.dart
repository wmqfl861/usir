// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';

/// Builds on how the account logs in, and on its login passphrase as the
/// server has it now. The server tells no phone when that changes, so this
/// asks once, and again when a page may have changed it
/// ([LoginGuardState.reload]).
class LoginGuardValue extends StatefulWidget {
  const LoginGuardValue({super.key, required this.builder});

  /// Builds on what is known so far.
  final Widget Function(BuildContext context, LoginGuardState state) builder;

  @override
  State<LoginGuardValue> createState() => LoginGuardState();
}

/// What a [LoginGuardValue] knows.
class LoginGuardState extends State<LoginGuardValue> {
  final _load = UserAction();
  bool _asked = false;

  /// How the account logs in; null until that is known.
  LoginIdentity? get login => _login;
  LoginIdentity? _login;

  /// The login passphrase; null until the server has said, and for an
  /// account that does not log in with codes.
  LoginGuard? get guard => _guard;
  LoginGuard? _guard;

  /// Why [guard] is not there; null while it is on its way.
  UsirError? get error => _load.error;

  /// Asks again; does nothing once the page is gone. What is known goes away
  /// until the server has said, or with [quietly] stays until then.
  Future<void> reload({bool quietly = false}) async {
    if (!mounted) return;
    final auth = CoreScope.of(context).auth();
    if (!quietly) setState(() => _guard = null);
    await _load.run(() async {
      final login = _login ?? await auth.loginIdentity();
      if (!mounted) return;
      setState(() => _login = login);
      if (login is! LoginIdentity_Email && login is! LoginIdentity_Phone) {
        return;
      }
      final guard = await auth.loginGuard();
      if (mounted) setState(() => _guard = guard);
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    reload();
  }

  @override
  void dispose() {
    _load.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _load,
    builder: (context, _) => widget.builder(context, this),
  );
}

/// Warns the user when somebody had the right code and got the login
/// passphrase wrong: whoever that was reads what is sent to the user.
class LoginGuardWarning extends StatelessWidget {
  const LoginGuardWarning._({
    required this.count,
    required this.last,
    required this.isEmail,
  });

  /// The warning, when there is a reason for it.
  static Widget? of(LoginGuardState state) => switch (state.guard) {
    LoginGuard(:final wrongAttempts, :final lastWrongAtMs?)
        when wrongAttempts > 0 =>
      LoginGuardWarning._(
        count: wrongAttempts,
        last: DateTime.fromMillisecondsSinceEpoch(lastWrongAtMs),
        isEmail: state.login is LoginIdentity_Email,
      ),
    _ => null,
  };

  /// How often, and when for the last time.
  final int count;
  final DateTime last;

  /// Whether the codes go to a mailbox and not to a phone number.
  final bool isEmail;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return NoticeCard(
      tone: Tone.danger,
      title: texts.securityGuardWrongTitle,
      text: texts.securityGuardWrong(
        count,
        fullTime(context, last),
        isEmail ? 'email' : 'phone',
      ),
    );
  }
}
