// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import '../messages/lookups.dart';
import 'l10n/me_localizations.dart';
import 'setting_rows.dart';

/// What notifications show.
class NotificationsPage extends StatelessWidget {
  const NotificationsPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return ReadOnlyValue(
      builder: (context, readOnly) => CoreValue<Settings>(
        stream: (core) => core.settings().settings(),
        builder: (context, settings) => settings == null
            ? UsirPage.custom(
                title: texts.meNotifications,
                body: const PageLoading(),
              )
            : UsirPage(
                title: texts.meNotifications,
                children: [
                  SettingChoices<NotificationContent>(
                    title: texts.meNotificationContent,
                    footer: texts.meNotificationNote,
                    choices: [
                      (
                        key: const Key('notifications.nameOnly'),
                        value: NotificationContent.nameOnly,
                        title: texts.meNotificationName,
                      ),
                      (
                        key: const Key('notifications.senderAndText'),
                        value: NotificationContent.senderAndText,
                        title: texts.meNotificationText,
                      ),
                    ],
                    value: settings.notificationContent,
                    onChange: readOnly
                        ? null
                        : (value) =>
                              CoreScope.of(context)
                                  .settings()
                                  .setNotificationContent(value: value),
                  ),
                ],
              ),
      ),
    );
  }
}
