// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/common_localizations.dart';

/// Puts [text] on the clipboard and says so.
Future<void> copyText(BuildContext context, String text) async {
  await Clipboard.setData(ClipboardData(text: text));
  if (context.mounted) {
    toast(context, CommonLocalizations.of(context).commonCopied);
  }
}

/// A row of a [Section] with a value that a tap copies, such as an account
/// ID or a link.
class CopyRow extends StatelessWidget {
  const CopyRow({super.key, required this.title, required this.value});

  /// What it is.
  final String title;

  /// What is copied, shown in full.
  final String value;

  @override
  Widget build(BuildContext context) => SectionRow(
    title: title,
    subtitle: value,
    opens: false,
    trailing: Icon(
      Icons.copy,
      size: 20,
      color: UsirColors.of(context).accent,
      semanticLabel: MaterialLocalizations.of(context).copyButtonLabel,
    ),
    onTap: () => copyText(context, value),
  );
}
