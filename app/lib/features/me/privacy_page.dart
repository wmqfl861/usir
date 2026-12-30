// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../messages/blocked_page.dart';
import '../messages/chat_texts.dart';
import '../messages/l10n/messages_localizations.dart';
import 'l10n/me_localizations.dart';
import 'own_data_page.dart';
import 'setting_rows.dart';

/// How the messages of private chats travel unless a chat has a choice of
/// its own, who can reach the user, and what the server has about them.
class PrivacyPage extends StatelessWidget {
  const PrivacyPage({super.key});

  @override
  Widget build(BuildContext context) => LoggedInValue(
    builder: (context, loggedIn) => CoreValue<Settings>(
      stream: (core) => core.settings().settings(),
      builder: (context, settings) => settings == null
          ? UsirPage.custom(
              title: MeLocalizations.of(context).mePrivacy,
              body: const PageLoading(),
            )
          : _page(context, settings, loggedIn: loggedIn),
    ),
  );

  Widget _page(
    BuildContext context,
    Settings settings, {
    required bool loggedIn,
  }) {
    final texts = MeLocalizations.of(context);
    final chatTexts = MessagesLocalizations.of(context);
    final api = CoreScope.of(context).settings();
    return UsirPage(
      title: texts.mePrivacy,
      banner: const AccountBanner(),
      children: [
        // Without a word from the server nobody knows that it has no relay.
        CoreValue(
          stream: (core) => core.settings().server(),
          builder: (context, server) {
            final hasRelay = server?.relayAvailable ?? true;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: Gaps.m,
              children: [
                Section(
                  title: chatTexts.messagesDelivery,
                  footer: texts.meDeliveryAll,
                  children: [
                    SettingSwitch(
                      key: const Key('privacy.neverServer'),
                      title: chatTexts.messagesNeverServer,
                      subtitle: chatTexts.messagesNeverServerText,
                      value: settings.neverServer,
                      onChange: loggedIn
                          ? (value) => api.setNeverServer(value: value)
                          : null,
                    ),
                    SettingSwitch(
                      key: const Key('privacy.hideIp'),
                      title: chatTexts.messagesHideIp,
                      subtitle: hasRelay || settings.hideIp
                          ? chatTexts.messagesHideIpText
                          : chatTexts.messagesNoRelay,
                      value: settings.hideIp,
                      onChange: loggedIn && (hasRelay || settings.hideIp)
                          ? (value) => api.setHideIp(value: value)
                          : null,
                      describe: chatErrorText,
                    ),
                  ],
                ),
                if (settings.hideIp && !hasRelay)
                  NoticeCard(
                    tone: Tone.warning,
                    text: chatTexts.messagesHideIpStuck,
                  ),
              ],
            );
          },
        ),
        Section(
          title: texts.meReach,
          children: [
            SettingSwitch(
              key: const Key('privacy.nudges'),
              title: texts.meNudges,
              subtitle: texts.meNudgesText,
              value: settings.acceptNudges,
              onChange: loggedIn
                  ? (value) => api.setAcceptNudges(value: value)
                  : null,
            ),
            SettingSwitch(
              key: const Key('privacy.fromCommunities'),
              title: texts.meFromCommunities,
              subtitle: texts.meFromCommunitiesText,
              value: settings.requestsFromCommunities,
              onChange: loggedIn
                  ? (value) => api.setRequestsFromCommunities(value: value)
                  : null,
            ),
            SectionRow(
              key: const Key('privacy.blocked'),
              title: chatTexts.messagesBlockedTitle,
              onTap: () => openPage<void>(context, const BlockedPage()),
            ),
          ],
        ),
        // The server answers nobody without a login.
        if (loggedIn)
          Section(
            title: texts.meYourData,
            children: [
              SectionRow(
                key: const Key('privacy.ownData'),
                title: texts.meOwnData,
                subtitle: texts.meOwnDataRowText,
                onTap: () => openPage<void>(context, const OwnDataPage()),
              ),
            ],
          ),
      ],
    );
  }
}
