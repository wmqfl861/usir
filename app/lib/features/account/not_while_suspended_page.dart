// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'read_only_page.dart';

/// In place of a step that gives a key identity another key or other
/// encryption keys, while the account is suspended: the profile says which
/// ones count, and the server lets nobody change it who is suspended. Says so,
/// and leads to why the account is.
class NotWhileSuspendedPage extends StatelessWidget {
  const NotWhileSuspendedPage({super.key, required this.heading});

  /// What the step is called.
  final String heading;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return StepPage(
      heading: heading,
      intro: texts.accountSuspendedNotNow,
      actions: [
        UsirButton(
          key: const Key('suspended.why'),
          label: texts.accountSuspendedWhy,
          rank: ButtonRank.secondary,
          onPressed: () => openPage<void>(context, const ReadOnlyPage()),
        ),
      ],
    );
  }
}
