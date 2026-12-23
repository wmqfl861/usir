// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/security_localizations.dart';

/// The choice of whoever leaves an account: do its messages stay on this
/// phone, to read, or are they deleted?
class MessagesHere extends StatelessWidget {
  const MessagesHere({
    super.key,
    required this.keep,
    required this.keepText,
    required this.onChanged,
  });

  /// Whether they stay.
  final bool keep;

  /// What they are good for when they do.
  final String keepText;

  /// Takes what the user chooses; without it they cannot choose now.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    VoidCallback? choose(bool value) => switch (onChanged) {
      final onChanged? => () => onChanged(value),
      null => null,
    };
    return Section(
      title: texts.securityMessagesHere,
      children: [
        ChoiceRow(
          key: const Key('messages.keep'),
          title: texts.securityMessagesKeep,
          subtitle: keepText,
          selected: keep,
          onTap: choose(true),
        ),
        ChoiceRow(
          key: const Key('messages.delete'),
          title: texts.securityMessagesDelete,
          subtitle: texts.securityMessagesDeleteText,
          selected: !keep,
          onTap: choose(false),
        ),
      ],
    );
  }
}
