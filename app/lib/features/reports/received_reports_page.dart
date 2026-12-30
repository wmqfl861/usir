// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../community_admin/admin_page.dart';
import '../conversation/message_texts.dart';
import 'l10n/reports_localizations.dart';
import 'received_report_page.dart';
import 'report_parts.dart';
import 'report_texts.dart';
import 'report_values.dart';

/// What the members of a community reported to its owner and admins: first
/// what the user has not dealt with, then the rest, each the latest first.
class ReceivedReportsPage extends StatelessWidget {
  const ReceivedReportsPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) => AdminPage.custom(
      community: community,
      title: ReportsLocalizations.of(context).reportsReceived,
      whileClosing: true,
      body: community.role == CommunityRole.member
          ? const NotAllowed()
          : ReceivedReportsValue(communityId: communityId, builder: _list),
    ),
  );

  Widget _list(BuildContext context, List<ReceivedReport> reports) {
    final texts = ReportsLocalizations.of(context);
    if (reports.isEmpty) {
      return PagePlaceholder(
        icon: Icons.flag_outlined,
        title: texts.reportsReceivedNone,
        text: texts.reportsReceivedNoneText,
      );
    }
    return ContentWidth(
      child: CustomScrollView(
        slivers: [
          for (final (heading, some) in [
            (texts.reportsOpen, [...reports.where((report) => !report.done)]),
            (texts.reportsDone, [...reports.where((report) => report.done)]),
          ])
            if (some.isNotEmpty) ...[
              SliverToBoxAdapter(child: ListHeading(text: heading)),
              SliverList.separated(
                itemCount: some.length,
                itemBuilder: (context, index) => _row(context, some[index]),
                separatorBuilder: (context, index) => const ListRowDivider(),
              ),
            ],
          SliverPadding(
            padding: EdgeInsets.only(
              bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, ReceivedReport report) {
    final texts = ReportsLocalizations.of(context);
    final reason = report.reason.label(context);
    final comment = oneLine(report.comment ?? '');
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
        DateTime.fromMillisecondsSinceEpoch(report.receivedAtMs),
      ),
      line: TextSpan(
        text: comment.isEmpty
            ? reason
            : texts.reportsReasonWith(reason, comment),
      ),
      below: [
        Text(
          texts.reportsBy(memberName(context, report.reporter.displayName)),
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
      ],
      onTap: () => openPage<void>(
        context,
        ReceivedReportPage(communityId: communityId, reportId: report.reportId),
      ),
    );
  }
}
