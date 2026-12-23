// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';

/// The last word about an account that the user has just deleted.
class AccountDeletedPage extends StatelessWidget {
  const AccountDeletedPage({
    super.key,
    required this.kept,
    required this.withApple,
  });

  /// Whether its messages stayed on this phone.
  final bool kept;

  /// Whether the user logged in to it with Apple, which keeps a list of such
  /// apps that nobody but they can change.
  final bool withApple;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return StepPage(
      heading: texts.securityDeleted,
      intro: kept ? texts.securityDeletedKept : texts.securityDeletedAll,
      actions: [
        UsirButton(
          key: const Key('deleted.done'),
          label: texts.securityDone,
          onPressed: () => closePage<void>(context),
        ),
      ],
      children: [
        if (withApple)
          NoticeCard(
            title: texts.securityDeletedApple,
            text: texts.securityDeletedAppleText,
            actions: [
              UsirButton(
                key: const Key('deleted.apple'),
                label: texts.securityDeletedAppleHelp,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: () =>
                    openAddress(context, texts.securityDeletedAppleUrl),
              ),
            ],
          ),
      ],
    );
  }
}
