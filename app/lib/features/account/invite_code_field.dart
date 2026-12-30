// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/account_localizations.dart';

/// The field for the invite code, on the pages of every way to sign up at a
/// server that asks for one.
class InviteCodeField extends StatelessWidget {
  const InviteCodeField({
    super.key,
    required this.server,
    required this.code,
    this.enabled = true,
    this.onChanged,
    this.onSubmitted,
  });

  /// The name of the server.
  final String server;

  /// Keeps what is typed.
  final TextEditingController? code;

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
    return LabeledField(
      label: texts.accountInviteLabel,
      field: (label) => TextField(
        key: const Key('login.inviteCode'),
        controller: code,
        enabled: enabled,
        autocorrect: false,
        enableSuggestions: false,
        textInputAction: TextInputAction.done,
        decoration: InputDecoration(
          label: label,
          helperText: texts.accountInviteHelper(server),
        ),
        onChanged: (_) => onChanged?.call(),
        onSubmitted: (_) => onSubmitted?.call(),
      ),
    );
  }
}
