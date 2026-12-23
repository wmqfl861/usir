// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/connection_watch.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../keys/replace_key_page.dart';
import 'l10n/account_localizations.dart';
import 'read_only_page.dart';

/// The `banner` of the three tabs, and of other pages where the account
/// matters: that this phone can only read now, which leads to why and to
/// what helps, that its key is only half replaced, which leads on, or that
/// messages do not go through. Nothing while all is well.
class AccountBanner extends StatelessWidget {
  const AccountBanner({super.key});

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => _of(context, session, security),
    ),
  );

  static Widget _of(
    BuildContext context,
    SessionState? session,
    SecurityState? security,
  ) {
    final texts = AccountLocalizations.of(context);
    if (session?.phase == SessionPhase.readOnly) {
      return StatusBanner(
        key: const Key('banner.readOnly'),
        text: switch (session?.reason) {
          SessionReason.loggedOut => texts.accountNoticeLoggedOut,
          SessionReason.logInAgain => texts.accountNoticeLogInAgain,
          SessionReason.accountDeleted => texts.accountNoticeDeleted,
          SessionReason.accountSuspended => texts.accountNoticeSuspended,
          SessionReason.takeoverEnded => texts.accountNoticeTakeoverEnded,
          _ => texts.accountNoticeDeviceGone,
        },
        onTap: () => openPage<void>(context, const ReadOnlyPage()),
      );
    }
    if (security?.keyReplacement == KeyReplacement.underWay) {
      return StatusBanner(
        key: const Key('banner.keyReplacement'),
        text: texts.accountNoticeKeyReplacement,
        onTap: () => openPage<void>(context, const ReplaceKeyPage()),
      );
    }
    return switch (ConnectionWatch.gapOf(context)) {
      Connection.noNetwork => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountNoNetwork,
      ),
      Connection.serverUnreachable => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountServerSilent,
      ),
      Connection.connecting => StatusBanner(
        key: const Key('banner.connection'),
        tone: Tone.info,
        text: texts.accountConnecting,
      ),
      _ => const SizedBox.shrink(),
    };
  }
}
