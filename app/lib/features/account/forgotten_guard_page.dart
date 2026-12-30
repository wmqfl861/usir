// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'operator_contact.dart';

/// What helps whoever has forgotten the login passphrase of an account on
/// [server]: a phone that is still logged in to it, or the operator of the
/// server, and how to reach them.
class ForgottenGuardPage extends StatelessWidget {
  const ForgottenGuardPage({super.key, required this.server});

  /// The name of the server.
  final String server;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    // What there is to say about the official server is on the website.
    final isOfficial = server == UsirConstants.officialServerName;
    return StepPage(
      heading: texts.accountGuardForgot,
      intro: texts.accountGuardForgotText(server),
      actions: [
        if (isOfficial)
          UsirButton(
            key: const Key('forgottenGuard.help'),
            label: texts.accountHelp,
            rank: ButtonRank.secondary,
            onPressed: () => openWebsite(context, WebsitePage.help),
          ),
      ],
      children: [if (!isOfficial) AskedOperatorContact(server: server)],
    );
  }
}
