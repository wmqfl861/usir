// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// What the operator of a server announces, the newest first.
class AnnouncementsPage extends StatelessWidget {
  const AnnouncementsPage({super.key, required this.announcements});

  /// The announcements.
  final List<Announcement> announcements;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    if (announcements.isEmpty) {
      return UsirPage.custom(
        title: texts.accountAnnouncements,
        body: PagePlaceholder(
          icon: Icons.campaign_outlined,
          title: texts.accountAnnouncementsNone,
        ),
      );
    }
    return UsirPage(
      title: texts.accountAnnouncements,
      children: [
        const OperatorNeeds(),
        for (final announcement in announcements)
          AnnouncementCard(announcement: announcement),
      ],
    );
  }
}

/// One announcement in full: plain text, as the operator wrote it.
class AnnouncementCard extends StatelessWidget {
  const AnnouncementCard({super.key, required this.announcement});

  /// The announcement.
  final Announcement announcement;

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    final colors = UsirColors.of(context);
    final updatedAt = DateTime.fromMillisecondsSinceEpoch(
      announcement.updatedAtMs,
    );
    return Section(
      children: [
        Padding(
          padding: const EdgeInsets.all(Gaps.l),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: Gaps.s,
            children: [
              if (announcement.title case final title?)
                Semantics(
                  header: true,
                  child: Text(title, style: texts.titleMedium),
                ),
              Text(
                fullTime(context, updatedAt),
                style: texts.bodySmall!.copyWith(color: colors.muted),
              ),
              SelectableText(announcement.body, style: texts.bodyLarge),
            ],
          ),
        ),
      ],
    );
  }
}

/// What [announcement] is about, in one line.
String announcementTitle(Announcement announcement) =>
    announcement.title ?? announcement.body.trim().split('\n').first;
