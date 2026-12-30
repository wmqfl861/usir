// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'code_page.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';
import 'reauth.dart';

/// The second verification of an account that logs in with codes: what the
/// user is about to confirm, then the code, after which the core library
/// does it and the page closes. See [verifyAgain].
class CodeReauthPage extends StatefulWidget {
  const CodeReauthPage({
    super.key,
    required this.reauth,
    required this.texts,
    this.onVerify,
  });

  /// The verification.
  final Reauth reauth;

  /// What it is for.
  final ReauthTexts texts;

  /// Hears of every try, which ends without an error once it is done.
  final void Function(Future<void> verifying)? onVerify;

  @override
  State<CodeReauthPage> createState() => _CodeReauthPageState();
}

class _CodeReauthPageState extends State<CodeReauthPage> {
  final _send = UserAction();
  CodeSent? _sent;

  /// Whether the core library is doing it.
  bool _doing = false;

  late final (LoginMethod, String) _to = switch (widget.reauth.identity()) {
    LoginIdentity_Email(:final address) => (LoginMethod.email, address),
    LoginIdentity_Phone(:final number) => (LoginMethod.phone, number),
    LoginIdentity_Google() || LoginIdentity_Apple() || LoginIdentity_Key() =>
      throw ArgumentError('this account does not log in with codes'),
  };

  @override
  void dispose() {
    _send.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    CodeSent? sent;
    await _send.run(() async => sent = await widget.reauth.sendCode());
    if (mounted) setState(() => _sent = sent);
  }

  Future<void> _verify(String code, String? loginGuard) async {
    setState(() => _doing = true);
    try {
      final verifying = widget.reauth.verifyCode(
        code: code,
        loginGuard: loginGuard,
      );
      widget.onVerify?.call(verifying);
      await verifying;
      if (mounted) closePageOf<void>(context);
    } finally {
      if (mounted) setState(() => _doing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final (method, address) = _to;
    final sent = _sent;
    if (sent == null) return _start(context, method, address);
    return PopScope(
      // Whoever leaves in between does not learn whether it was done.
      canPop: !_doing,
      child: CodePage(
        method: method,
        address: address,
        sent: sent,
        send: widget.reauth.sendCode,
        action: widget.texts.action,
        submit: _verify,
        describe: widget.texts.describe,
        guardIntro: widget.texts.guardIntro,
        onGuardForgotten: switch (widget.texts.guardForgotten) {
          final text? => () => tell(
            context,
            title: AccountLocalizations.of(context).accountGuardForgot,
            text: text,
          ),
          null => null,
        },
      ),
    );
  }

  Widget _start(BuildContext context, LoginMethod method, String address) {
    final texts = AccountLocalizations.of(context);
    return ListenableBuilder(
      listenable: _send,
      builder: (context, _) => StepPage(
        heading: widget.texts.heading,
        intro: widget.texts.intro,
        actions: [
          UsirButton(
            key: const Key('reauth.send'),
            label: texts.accountSendCode,
            busy: _send.running,
            onPressed: _go,
          ),
        ],
        children: [
          Section(
            footer: texts.accountReauthCode,
            children: [
              SectionRow(
                title: loginMethodName(context, method),
                subtitle: address,
              ),
            ],
          ),
          if (_send.error case final error?)
            ErrorNotice(
              error: error,
              text: startErrorText(context, error, method),
            ),
        ],
      ),
    );
  }
}
