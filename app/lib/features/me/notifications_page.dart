// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../platform/push.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/phone_notices.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';
import 'notice_ways.dart';
import 'setting_rows.dart';

/// How the user hears of new messages while the app is closed, and what
/// notifications show.
class NotificationsPage extends StatelessWidget {
  const NotificationsPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final push = PhoneNotices.pushOf(context);
    return ReadOnlyValue(
      builder: (context, readOnly) => CoreValue<Settings>(
        stream: (core) => core.settings().settings(),
        builder: (context, settings) {
          if (settings == null) {
            return UsirPage.custom(
              title: texts.meNotifications,
              body: const PageLoading(),
            );
          }
          final content = _content(context, settings, readOnly: readOnly);
          if (push == null) {
            return UsirPage(title: texts.meNotifications, children: [content]);
          }
          return ListenableBuilder(
            listenable: Listenable.merge([push.ways, push.problem]),
            builder: (context, _) => UsirPage(
              title: texts.meNotifications,
              children: [..._ways(push), content],
            ),
          );
        },
      ),
    );
  }

  static List<Widget> _ways(PhonePush push) {
    final problem = push.problem.value;
    final areMissing = problem != null && problem != NoticeProblem.heldBack;
    final NoticeWays(:possible, :chosen, :maker) = push.ways.value;
    return [
      if (areMissing) NoticeProblemCard(push: push, problem: problem),
      // An iPhone has nothing to choose from.
      if (possible.isNotEmpty) NoticeWaysSection(push: push),
      if (!areMissing)
        if (chosen == NoticeWay.ownConnection)
          OwnConnectionSteps(push: push)
        else if (maker != null)
          LateNoticesSection(push: push),
    ];
  }

  static Widget _content(
    BuildContext context,
    Settings settings, {
    required bool readOnly,
  }) {
    final texts = MeLocalizations.of(context);
    return SettingChoices<NotificationContent>(
      title: texts.meNotificationContent,
      footer: texts.meNotificationNote,
      choices: [
        SettingChoice(
          key: const Key('notifications.nameOnly'),
          value: NotificationContent.nameOnly,
          title: texts.meNotificationName,
        ),
        SettingChoice(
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
    );
  }
}
