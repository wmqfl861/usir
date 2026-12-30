// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math' show max;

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
    required this.sent,
    required this.send,
    required this.action,
    required this.submit,
    this.describe,
    this.guardIntro,
    this.guardForgotten,
  });

  /// With an email address or a phone number.
  final LoginMethod method;

  /// Where the code went, as the user typed it.
  final String address;

  /// What sending the code answered.
  final CodeSent sent;

  /// Sends another code.
  final Future<CodeSent> Function() send;

  /// What the code is for, as the label of the button.
  final String action;

  /// Does that with the code and the login passphrase, if it was asked for.
  /// The page stays as it is afterwards: after a login the app closes it,
  /// when the session changes.
  final Future<void> Function(String code, String? loginGuard) submit;

  /// What to tell the user when [submit] failed for a reason of its own; null
  /// for the reasons that are those of a login.
  final String? Function(BuildContext context, UsirError error)? describe;

  /// Why the login passphrase is needed, too; by default for logging in.
  final String? guardIntro;

  /// What helps whoever has forgotten the login passphrase, where the server
  /// asks for it.
  final String? guardForgotten;

  @override
  State<CodePage> createState() => _CodePageState();
}

class _CodePageState extends State<CodePage> {
  final _code = TextEditingController();
  final _guard = TextEditingController();
  final _submit = UserAction();
  final _resend = UserAction();
  late CodeSent _sent = widget.sent;
  int _codes = 1;
  bool _asksForGuard = false;
  bool _done = false;

  @override
  void dispose() {
    _code.dispose();
    _guard.dispose();
    _submit.dispose();
    _resend.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    _resend.clear();
    final went = await _submit.run(
      () => widget.submit(_code.text, _asksForGuard ? _guard.text : null),
    );
    if (!mounted) return;
    switch (_submit.error?.code) {
      case UsirErrorCodes.authLoginGuardRequired:
        _submit.clear();
        setState(() => _asksForGuard = true);
      case UsirErrorCodes.authCodeExpired:
        _code.clear();
        _guard.clear();
        setState(() => _asksForGuard = false);
      default:
        setState(() => _done = went);
    }
  }

  Future<void> _sendAgain() async {
    _submit.clear();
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
    listenable: Listenable.merge([_submit, _resend, _code, _guard]),
    builder: (context, _) =>
        _asksForGuard ? _guardStep(context) : _codeStep(context),
  );

  bool get _busy => _submit.running || _done;

  Widget _codeStep(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final error = _submit.error;
    final wrong = error?.code == UsirErrorCodes.authCodeInvalid;
    return StepPage(
      heading: texts.accountCodeHeading,
      intro: texts.accountCodeIntro(
        widget.address,
        // Less than a minute is left of one from before the app was closed.
        max(1, Duration(milliseconds: _sent.validMs).inMinutes),
      ),
      actions: [
        UsirButton(
          key: const Key('code.go'),
          label: widget.action,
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
          error: wrong ? _describe(context, error!) : null,
          onCompleted: (_) => _go(),
        ),
        if (error != null && !wrong)
          ErrorNotice(error: error, text: _describe(context, error)),
        if (_resend.error case final error?)
          ErrorNotice(
            error: error,
            text: startErrorText(context, error, widget.method),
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
    final error = _submit.error;
    final wrong = error?.code == UsirErrorCodes.authLoginGuardInvalid;
    return StepPage(
      heading: texts.accountGuardHeading,
      intro: widget.guardIntro ?? texts.accountGuardIntro,
      actions: [
        UsirButton(
          key: const Key('code.go'),
          label: widget.action,
          busy: _busy,
          onPressed: _guard.text.isEmpty ? null : _go,
        ),
        if (widget.guardForgotten case final text?)
          UsirButton(
            key: const Key('code.guardForgotten'),
            label: texts.accountGuardForgot,
            rank: ButtonRank.plain,
            onPressed: () =>
                tell(context, title: texts.accountGuardForgot, text: text),
          ),
      ],
      children: [
        SecretField(
          key: const Key('code.guard'),
          controller: _guard,
          label: texts.accountGuardLabel,
          autofocus: true,
          enabled: !_busy,
          error: wrong ? _describe(context, error!) : null,
          onChanged: (_) => _submit.clear(),
          onSubmitted: (typed) {
            if (typed.isNotEmpty) _go();
          },
        ),
        if (error != null && !wrong)
          ErrorNotice(error: error, text: _describe(context, error)),
      ],
    );
  }

  String _describe(BuildContext context, UsirError error) =>
      widget.describe?.call(context, error) ??
      logInErrorText(context, error, widget.method);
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
