// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'operator_contact.dart';

/// What helps whoever has forgotten the login passphrase of an account on
/// [server]: a phone that is still logged in to it, or the operator of the
/// server, and how to reach them.
class ForgottenGuardPage extends StatefulWidget {
  const ForgottenGuardPage({super.key, required this.server});

  /// The name of the server.
  final String server;

  @override
  State<ForgottenGuardPage> createState() => _ForgottenGuardPageState();
}

class _ForgottenGuardPageState extends State<ForgottenGuardPage> {
  final _ask = UserAction();
  bool _hasAsked = false;
  ServerInfo? _info;

  /// What there is to say about the official server is on the website.
  bool get _isOfficial => widget.server == UsirConstants.officialServerName;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked || _isOfficial) return;
    _hasAsked = true;
    unawaited(_load());
  }

  @override
  void dispose() {
    _ask.dispose();
    super.dispose();
  }

  Future<void> _load() => _ask.run(() async {
    final auth = CoreScope.of(context).auth();
    final info = await auth.serverInfo(server: widget.server);
    if (mounted) setState(() => _info = info);
  });

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return ListenableBuilder(
      listenable: _ask,
      builder: (context, _) => StepPage(
        heading: texts.accountGuardForgot,
        intro: texts.accountGuardForgotText(widget.server),
        actions: [
          if (_isOfficial)
            UsirButton(
              key: const Key('forgottenGuard.help'),
              label: texts.accountHelp,
              rank: ButtonRank.secondary,
              onPressed: () => openWebsite(context, WebsitePage.help),
            ),
        ],
        children: [
          if (_info case final info?)
            OperatorContactSection(server: info)
          else if (_ask.error case final error?)
            ErrorNotice(
              error: error,
              actions: [
                UsirButton(
                  key: const Key('forgottenGuard.retry'),
                  label: CommonLocalizations.of(context).commonRetry,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: _load,
                ),
              ],
            ),
        ],
      ),
    );
  }
}
