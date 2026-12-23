// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'code_page.dart';
import 'human_check.dart';
import 'l10n/account_localizations.dart';
import 'login_draft.dart';
import 'login_texts.dart';

/// Asks for the email address or the phone number to sign up or log in with,
/// and sends a code there.
class AddressPage extends StatefulWidget {
  const AddressPage({super.key, required this.draft, required this.method})
    : assert(method == LoginMethod.email || method == LoginMethod.phone);

  /// The login.
  final LoginDraft draft;

  /// With an email address or a phone number.
  final LoginMethod method;

  @override
  State<AddressPage> createState() => _AddressPageState();
}

class _AddressPageState extends State<AddressPage> {
  /// The country that a phone number is of unless the user writes another
  /// one.
  static const _mainlandChina = '+86';

  late final _address = TextEditingController(
    text: _isPhone ? '$_mainlandChina ' : null,
  );
  final _send = UserAction();
  HumanCheck? _humanCheck;

  bool get _isPhone => widget.method == LoginMethod.phone;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _humanCheck ??= HumanCheck(
      CoreScope.of(context),
      server: widget.draft.server.serverName,
      method: widget.method,
    );
  }

  @override
  void dispose() {
    _address.dispose();
    _send.dispose();
    _humanCheck?.dispose();
    super.dispose();
  }

  bool get _isEmpty {
    final typed = _address.text.trim();
    return typed.isEmpty || typed == _mainlandChina;
  }

  Future<void> _go() async {
    final core = CoreScope.of(context);
    final draft = widget.draft;
    final address = _address.text.trim();
    final to = _isPhone
        ? CodeAddress.phone(number: address)
        : CodeAddress.email(address: address);
    Future<CodeSent> send() => core.auth().sendLoginCode(
      server: draft.server.serverName,
      to: to,
      inviteCode: draft.givenInviteCode,
    );
    late CodeSent sent;
    if (!await _send.run(() async => sent = await send()) || !mounted) return;
    await openPage<void>(
      context,
      CodePage(
        method: widget.method,
        address: address,
        serverName: draft.server.serverName,
        sent: sent,
        send: send,
        logIn: (code, loginGuard) async => draft.onLoggedIn(
          await core.auth().logInWithCode(code: code, loginGuard: loginGuard),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final draft = widget.draft;
    return ListenableBuilder(
      listenable: Listenable.merge([_address, _send, _humanCheck]),
      builder: (context, _) {
        final canGo = !_isEmpty && !_send.running;
        return StepPage(
          heading: _isPhone
              ? texts.accountPhoneHeading
              : texts.accountEmailHeading,
          intro: _isPhone ? texts.accountPhoneIntro : texts.accountEmailIntro,
          actions: [
            UsirButton(
              key: const Key('address.send'),
              label: texts.accountSendCode,
              busy: _send.running,
              onPressed: _isEmpty ? null : _go,
            ),
          ],
          children: [
            TextField(
              key: const Key('address.field'),
              controller: _address,
              enabled: !_send.running,
              autofocus: true,
              autocorrect: false,
              enableSuggestions: false,
              autofillHints: [
                _isPhone ? AutofillHints.telephoneNumber : AutofillHints.email,
              ],
              keyboardType: _isPhone
                  ? TextInputType.phone
                  : TextInputType.emailAddress,
              textInputAction: draft.server.inviteCodeRequired
                  ? TextInputAction.next
                  : TextInputAction.done,
              decoration: InputDecoration(
                labelText: _isPhone
                    ? texts.accountPhoneLabel
                    : texts.accountEmailLabel,
              ),
              onChanged: (_) => _send.clear(),
              onSubmitted: (_) {
                if (canGo && !draft.server.inviteCodeRequired) _go();
              },
            ),
            if (_isPhone && _address.text.trimLeft().startsWith(_mainlandChina))
              NoticeCard(text: texts.accountPhoneRealName),
            if (draft.server.inviteCodeRequired)
              InviteCodeField(
                draft: draft,
                enabled: !_send.running,
                onChanged: _send.clear,
                onSubmitted: canGo ? _go : null,
              ),
            if (_send.error case final error?)
              ErrorNotice(
                error: error,
                text: sendCodeErrorText(context, error, widget.method),
              ),
            if (_humanCheck?.done case final done? when _send.running)
              ProgressLine(label: texts.accountHumanCheck, value: done),
          ],
        );
      },
    );
  }
}

/// The field for the invite code, on the pages of every way to sign up at a
/// server that asks for one.
class InviteCodeField extends StatelessWidget {
  const InviteCodeField({
    super.key,
    required this.draft,
    this.enabled = true,
    this.onChanged,
    this.onSubmitted,
  });

  /// The login that keeps the code.
  final LoginDraft draft;

  /// Whether it can be changed now.
  final bool enabled;

  /// Called on every change.
  final VoidCallback? onChanged;

  /// Goes on when the user is done; without it the key on the keyboard only
  /// puts it away.
  final VoidCallback? onSubmitted;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return TextField(
      key: const Key('login.inviteCode'),
      controller: draft.inviteCode,
      enabled: enabled,
      autocorrect: false,
      enableSuggestions: false,
      textInputAction: TextInputAction.done,
      decoration: InputDecoration(
        labelText: texts.accountInviteLabel,
        helperText: texts.accountInviteHelper(draft.server.serverName),
        helperMaxLines: 4,
      ),
      onChanged: (_) => onChanged?.call(),
      onSubmitted: (_) => onSubmitted?.call(),
    );
  }
}
