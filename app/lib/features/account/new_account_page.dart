// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// Says that the login has made a new account. Whoever expected their old
/// one learns here that they used another address or server this time.
class NewAccountPage extends StatelessWidget {
  const NewAccountPage({super.key, required this.onNext});

  /// Goes on to what comes next.
  final VoidCallback onNext;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return StepPage(
      heading: texts.accountNewHeading,
      intro: texts.accountNewIntro,
      actions: [
        UsirButton(
          key: const Key('newAccount.next'),
          label: CommonLocalizations.of(context).commonNext,
          onPressed: onNext,
        ),
      ],
      children: [NoticeCard(text: texts.accountNewUnexpected)],
    );
  }
}
