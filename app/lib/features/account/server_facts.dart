// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';

/// What a server says about itself: how to sign up there, and how long it
/// keeps what goes through it. Leaves out what the server does not say.
class ServerFacts extends StatelessWidget {
  const ServerFacts({super.key, required this.server});

  /// The server.
  final ServerInfo server;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final ServerRetention(
      :privateDays,
      :communityDaysDefault,
      :communityDaysMin,
      :communityDaysMax,
    ) = server.retention;
    return Column(
      spacing: Gaps.xl,
      children: [
        Section(
          children: [
            SectionRow(
              title: texts.accountServerSignUp,
              value: server.signUpMethods.isEmpty
                  ? texts.accountServerNoSignUp
                  : loginMethodNames(context, server.signUpMethods),
            ),
            if (server.signUpMethods.isNotEmpty)
              SectionRow(
                title: texts.accountServerInvite,
                value: server.inviteCodeRequired
                    ? texts.accountServerInviteNeeded
                    : texts.accountServerInviteFree,
              ),
          ],
        ),
        if (privateDays != null || communityDaysDefault != null)
          Section(
            title: texts.accountServerKeeps,
            footer: texts.accountServerKeepsText,
            children: [
              if (privateDays != null)
                SectionRow(
                  title: texts.accountServerPrivateDays,
                  value: texts.accountDays(privateDays),
                ),
              if (communityDaysDefault != null)
                SectionRow(
                  title: texts.accountServerCommunityDays,
                  value: texts.accountDays(communityDaysDefault),
                  subtitle: communityDaysMin == null || communityDaysMax == null
                      ? null
                      : texts.accountServerCommunityDaysHint(
                          communityDaysMin,
                          communityDaysMax,
                        ),
                ),
            ],
          ),
        Section(
          children: [
            SectionRow(
              title: texts.accountServerRelay,
              value: server.relayAvailable
                  ? texts.accountServerRelayYes
                  : texts.accountServerRelayNo,
            ),
            SectionRow(
              title: texts.accountServerVersion,
              value: server.version,
            ),
          ],
        ),
      ],
    );
  }
}
