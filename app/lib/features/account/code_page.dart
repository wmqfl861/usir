// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';

/// Asks for the code that was sent to an address, and for the login
/// passphrase when the account has one. The code is not used up by then:
/// the same one goes along with the passphrase.
class CodePage extends StatefulWidget {
  const CodePage({
    super.key,
    required this.method,
    required this.address,
    required this.serverName,
    required this.sent,
    required this.send,
    required this.logIn,
  });

  /// With an email address or a phone number.
  final LoginMethod method;

  /// Where the code went, as the user typed it.
  final String address;

  /// The server of the account.
  final String serverName;

  /// What sending the code answered.
  final CodeSent sent;

  /// Sends another code.
  final Future<CodeSent> Function() send;

  /// Logs in with the code and the login passphrase, if it was asked for.
  /// The page stays as it is afterwards; the app closes it when the session
  /// changes.
  final Future<void> Function(String code, String? loginGuard) logIn;

  @override
  State<CodePage> createState() => _CodePageState();
}

class _CodePageState extends State<CodePage> {
  final _code = TextEditingController();
  final _guard = TextEditingController();
  final _logIn = UserAction();
  final _resend = UserAction();
  late CodeSent _sent = widget.sent;
  int _codes = 1;
  bool _asksForGuard = false;
  bool _loggedIn = false;

  @override
  void dispose() {
    _code.dispose();
    _guard.dispose();
    _logIn.dispose();
    _resend.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    _resend.clear();
    final went = await _logIn.run(
      () => widget.logIn(_code.text, _asksForGuard ? _guard.text : null),
    );
    if (!mounted) return;
    switch (_logIn.error?.code) {
      case UsirErrorCodes.authLoginGuardRequired:
        _logIn.clear();
        setState(() => _asksForGuard = true);
      case UsirErrorCodes.authCodeExpired:
        _code.clear();
        _guard.clear();
        setState(() => _asksForGuard = false);
      default:
        setState(() => _loggedIn = went);
    }
  }

  Future<void> _sendAgain() async {
    _logIn.clear();
    late CodeSent sent;
    final went = await _resend.run(() async => sent = await widget.send());
    if (!went || !mounted) return;
    _code.clear();
    setState(() {
      _sent = sent;
      _codes++;
    });
    toast(context, AccountLocalizations.of(context).accountCodeResent);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_logIn, _resend, _code, _guard]),
    builder: (context, _) =>
        _asksForGuard ? _guardStep(context) : _codeStep(context),
  );

  bool get _busy => _logIn.running || _loggedIn;

  Widget _codeStep(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final error = _logIn.error;
    final wrong = error?.code == UsirErrorCodes.authCodeInvalid;
    return StepPage(
      heading: texts.accountCodeHeading,
      intro: texts.accountCodeIntro(
        widget.address,
        Duration(milliseconds: _sent.validMs).inMinutes,
      ),
      actions: [
        UsirButton(
          key: const Key('code.logIn'),
          label: texts.accountLogIn,
          busy: _busy,
          onPressed: _code.text.length == _codeLength ? _go : null,
        ),
        _ResendButton(
          // The wait begins anew with every code.
          key: ValueKey(_codes),
          wait: Duration(milliseconds: _sent.resendAfterMs),
          busy: _resend.running,
          onPressed: _busy ? null : _sendAgain,
        ),
      ],
      children: [
        CodeField(
          key: const Key('code.field'),
          controller: _code,
          label: texts.accountCodeLabel,
          length: _codeLength,
          enabled: !_busy && !_resend.running,
          error: wrong ? texts.accountErrorCodeInvalid : null,
          onCompleted: (_) => _go(),
        ),
        if (error != null && !wrong) _error(context, error),
        if (_resend.error case final error?)
          ErrorNotice(
            error: error,
            text: sendCodeErrorText(context, error, widget.method),
          ),
        Text(
          widget.method == LoginMethod.phone
              ? texts.accountCodeNoneSms
              : texts.accountCodeNone,
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
      ],
    );
  }

  static const _codeLength = 6;

  Widget _guardStep(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final error = _logIn.error;
    final wrong = error?.code == UsirErrorCodes.authLoginGuardInvalid;
    return StepPage(
      heading: texts.accountGuardHeading,
      intro: texts.accountGuardIntro,
      actions: [
        UsirButton(
          key: const Key('code.logIn'),
          label: texts.accountLogIn,
          busy: _busy,
          onPressed: _guard.text.isEmpty ? null : _go,
        ),
        UsirButton(
          key: const Key('code.guardForgotten'),
          label: texts.accountGuardForgot,
          rank: ButtonRank.plain,
          onPressed: () => tell(
            context,
            title: texts.accountGuardForgot,
            text: texts.accountGuardForgotText(widget.serverName),
          ),
        ),
      ],
      children: [
        SecretField(
          key: const Key('code.guard'),
          controller: _guard,
          label: texts.accountGuardLabel,
          autofocus: true,
          enabled: !_busy,
          error: wrong ? logInErrorText(context, error!, widget.method) : null,
          onChanged: (_) => _logIn.clear(),
          onSubmitted: (typed) {
            if (typed.isNotEmpty) _go();
          },
        ),
        if (error != null && !wrong) _error(context, error),
      ],
    );
  }

  Widget _error(BuildContext context, UsirError error) => ErrorNotice(
    error: error,
    text: logInErrorText(context, error, widget.method),
  );
}

/// The button that sends another code, once the user has waited long
/// enough.
class _ResendButton extends StatefulWidget {
  const _ResendButton({
    super.key,
    required this.wait,
    required this.busy,
    required this.onPressed,
  });

  final Duration wait;
  final bool busy;
  final VoidCallback? onPressed;

  @override
  State<_ResendButton> createState() => _ResendButtonState();
}

class _ResendButtonState extends State<_ResendButton> {
  late final DateTime _from = clock.now().add(widget.wait);
  Timer? _tick;

  Duration get _left => _from.difference(clock.now());

  @override
  void initState() {
    super.initState();
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      setState(() {});
      if (_left <= Duration.zero) _tick?.cancel();
    });
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final left = _left;
    final waits = left > Duration.zero;
    return UsirButton(
      key: const Key('code.resend'),
      label: waits
          ? texts.accountCodeResendIn(waitText(context, left))
          : texts.accountCodeResend,
      rank: ButtonRank.plain,
      busy: widget.busy,
      onPressed: waits ? null : widget.onPressed,
    );
  }
}
