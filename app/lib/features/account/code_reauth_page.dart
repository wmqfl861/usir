// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'code_page.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';

/// The second verification of an account that logs in with codes: what the
/// user is about to confirm, then the code, after which the core library
/// does it. Closes with true then.
class CodeReauthPage extends StatefulWidget {
  const CodeReauthPage({
    super.key,
    required this.reauth,
    required this.heading,
    required this.intro,
    required this.action,
    this.describe,
  });

  /// The verification.
  final Reauth reauth;

  /// What the user confirms, and what comes of it.
  final String heading;
  final String intro;

  /// The same in a word or two, as the label of the button that does it.
  final String action;

  /// What to tell the user when it failed for a reason of its own.
  final String? Function(BuildContext context, UsirError error)? describe;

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
      await widget.reauth.verifyCode(code: code, loginGuard: loginGuard);
      if (mounted) closePage(context, true);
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
        action: widget.action,
        submit: _verify,
        describe: widget.describe,
      ),
    );
  }

  Widget _start(BuildContext context, LoginMethod method, String address) {
    final texts = AccountLocalizations.of(context);
    return ListenableBuilder(
      listenable: _send,
      builder: (context, _) => StepPage(
        heading: widget.heading,
        intro: widget.intro,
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
