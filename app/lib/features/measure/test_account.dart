// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../account/login_texts.dart';
import 'connection_page.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measuring.dart';

/// Makes the account that a test needs, on a server that the tester names.
class TestAccountForm extends StatefulWidget {
  const TestAccountForm({
    super.key,
    required this.kit,
    required this.inviteCode,
    required this.onMade,
  });

  /// What the pages work with.
  final MeasureKit kit;

  /// The invite code, for the page to use again.
  final TextEditingController inviteCode;

  /// The account is there.
  final Future<void> Function() onMade;

  @override
  State<TestAccountForm> createState() => _TestAccountFormState();
}

class _TestAccountFormState extends State<TestAccountForm> {
  late final _server = TextEditingController(
    text: widget.kit.settings.serverName ?? Uri.tryParse(measureServer)?.host,
  );
  final _making = UserAction();

  @override
  void dispose() {
    _server.dispose();
    _making.dispose();
    super.dispose();
  }

  Future<void> _make() async {
    FocusScope.of(context).unfocus();
    final diagnostics = CoreScope.of(context).diagnostics();
    final kit = widget.kit;
    final server = _server.text.trim();
    await _making.run(() async {
      kit.settings = kit.settings.copyWith(serverName: server);
      await diagnostics.prepareTestAccount(
        server: server,
        inviteCode: widget.inviteCode.trimmed,
      );
    });
    // Also after an error: the account may be there all the same.
    await widget.onMade();
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_server, _making]),
      builder: (context, _) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.xl,
        children: [
          MeasureField(
            key: const Key('measure.serverName'),
            controller: _server,
            label: texts.measureServerName,
            helper: texts.measureServerNameHelper,
            keyboard: TextInputType.url,
            enabled: !_making.running,
          ),
          InviteCodeField(
            controller: widget.inviteCode,
            enabled: !_making.running,
          ),
          if (_making.error != null)
            ActionError(
              action: _making,
              describe: (context, error) =>
                  testAccountErrorText(context, error, _server.text.trim()),
            ),
          UsirButton(
            key: const Key('measure.prepare'),
            label: texts.measurePrepare,
            busy: _making.running,
            onPressed: _server.text.trim().isEmpty ? null : _make,
          ),
        ],
      ),
    );
  }
}

/// The field for the invite code of the test server.
class InviteCodeField extends StatelessWidget {
  const InviteCodeField({
    super.key,
    required this.controller,
    required this.enabled,
  });

  /// What is in it.
  final TextEditingController controller;

  /// Whether it can be changed now.
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return MeasureField(
      key: const Key('measure.inviteCode'),
      controller: controller,
      label: texts.measureInviteCode,
      helper: texts.measureInviteCodeHelper,
      enabled: enabled,
    );
  }
}

/// What the tester typed.
extension TrimmedText on TextEditingController {
  /// Without the spaces around it, null when nothing else is there.
  String? get trimmed => switch (text.trim()) {
    '' => null,
    final text => text,
  };
}

/// What to tell a tester about [error] with an account on [server].
String testAccountErrorText(
  BuildContext context,
  UsirError error,
  String server,
) => switch (error.code) {
  'USIR_DIAGNOSTICS_BUSY' => measureErrorText(context, error),
  'USIR_DIAGNOSTICS_ACCOUNT_IN_USE' => MeasureLocalizations.of(
    context,
  ).measureAccountInUse,
  UsirErrorCodes.authInviteCodeRequired ||
  UsirErrorCodes.authInviteCodeInvalid => logInErrorText(
    context,
    error,
    LoginMethod.key,
  ),
  _ => serverErrorText(context, error, server),
};
