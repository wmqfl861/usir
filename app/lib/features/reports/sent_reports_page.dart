// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../community_admin/admin_page.dart';
import 'l10n/reports_localizations.dart';
import 'report_parts.dart';
import 'report_texts.dart';
import 'report_values.dart';
import 'sent_report_page.dart';

/// The reports that the user sent to the owner and admins of a community,
/// the latest first, and how far each of them is.
class SentReportsPage extends StatelessWidget {
  const SentReportsPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    builder: (context, community) {
      final texts = ReportsLocalizations.of(context);
      return AdminPage.custom(
        community: community,
        title: texts.reportsMine,
        whileClosing: true,
        body: SentReportsValue(
          communityId: communityId,
          builder: (context, reports) => reports.isEmpty
              ? PagePlaceholder(
                  icon: Icons.flag_outlined,
                  title: texts.reportsMineNone,
                  text: texts.reportsMineNoneText,
                )
              : ContentWidth(
                  child: ListView.separated(
                    itemCount: reports.length,
                    itemBuilder: (context, index) =>
                        _row(context, reports[index]),
                    separatorBuilder: (context, index) =>
                        const ListRowDivider(),
                  ),
                ),
        ),
      );
    },
  );

  Widget _row(BuildContext context, SentReport report) {
    final texts = ReportsLocalizations.of(context);
    final colors = UsirColors.of(context);
    final (:tone, :title, text: _) = report.status(context);
    final asks = report.asksUser;
    return ListRow(
      key: Key('report.${report.reportId}'),
      leading: ReportedPicture(reported: report.reported),
      title: reportedText(
        context,
        report.reported,
        message: report.message != null,
      ),
      wholeTitle: true,
      time: listTime(
        context,
        DateTime.fromMillisecondsSinceEpoch(report.sentAtMs),
      ),
      line: TextSpan(text: report.reason.label(context)),
      wholeLine: true,
      below: [
        Text(
          asks ? texts.reportsAsks : title,
          style: Theme.of(context).textTheme.bodyMedium!.copyWith(
            color: asks || tone == Tone.warning
                ? Tone.warning.ink(colors)
                : colors.muted,
          ),
        ),
      ],
      onTap: () => openPage<void>(
        context,
        SentReportPage(communityId: communityId, reportId: report.reportId),
      ),
    );
  }
}
