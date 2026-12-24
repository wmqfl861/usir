// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../communities/community_value.dart';
import '../community_admin/admin_page.dart';
import 'l10n/reports_localizations.dart';
import 'report_parts.dart';
import 'report_texts.dart';
import 'report_values.dart';

/// One report that a member sent to the owner and admins of a community: who
/// and what it is about, with the way to the message and to the member, and
/// who sent it.
class ReceivedReportPage extends StatelessWidget {
  const ReceivedReportPage({
    super.key,
    required this.communityId,
    required this.reportId,
  });

  /// The community.
  final String communityId;

  /// The report.
  final String reportId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = ReportsLocalizations.of(context);
      Widget frame(Widget body) => AdminPage.custom(
        community: community,
        title: texts.reportsReport,
        whileClosing: true,
        body: body,
      );
      if (community.role == CommunityRole.member) {
        return frame(const NotAllowed());
      }
      return ReceivedReportsValue(
        communityId: communityId,
        frame: frame,
        builder: (context, reports) {
          final report = reports
              .where((report) => report.reportId == reportId)
              .firstOrNull;
          return report == null
              ? frame(const ReportGone())
              : _Received(community: community, report: report);
        },
      );
    },
  );
}

class _Received extends StatefulWidget {
  const _Received({required this.community, required this.report});

  final CommunityView community;
  final ReceivedReport report;

  @override
  State<_Received> createState() => _ReceivedState();
}

class _ReceivedState extends State<_Received> {
  final _mark = UserAction();

  @override
  void dispose() {
    _mark.dispose();
    super.dispose();
  }

  Future<void> _onMark({required bool done}) async {
    final core = CoreScope.of(context);
    final marked = await _mark.run(
      () => withCommunity(
        core,
        widget.community.communityId,
        (community) => community.setReportDone(
          reportId: widget.report.reportId,
          done: done,
        ),
      ),
    );
    if (!marked || !done || !mounted) return;
    // On to the next one, in the list.
    toast(context, ReportsLocalizations.of(context).reportsMarkedDone);
    closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final community = widget.community;
    final report = widget.report;
    final message = report.unconfirmed ? null : report.message;
    return AdminPage(
      community: community,
      title: texts.reportsReport,
      whileClosing: true,
      children: [
        if (report.unconfirmed)
          NoticeCard(
            key: const Key('report.unconfirmed'),
            tone: Tone.warning,
            title: texts.reportsUnconfirmed,
            text: texts.reportsUnconfirmedText,
          ),
        if (report.reported != null || message != null)
          ReportedSection(
            community: community,
            reported: report.reported,
            message: message,
            // Not so much of it works on somebody who left or runs it, too.
            footer: report.reported?.role == CommunityRole.member
                ? texts.reportsDealHere
                : null,
          ),
        ReportSection(
          reason: report.reason,
          comment: report.comment,
          sentAtMs: report.sentAtMs,
        ),
        Section(
          title: texts.reportsReporter,
          children: [
            ReportPersonRow(community: community, person: report.reporter),
          ],
        ),
        ListenableBuilder(
          listenable: _mark,
          builder: (context, _) => UsirButton(
            key: const Key('report.mark'),
            label: report.done ? texts.reportsMarkOpen : texts.reportsMarkDone,
            rank: report.done ? ButtonRank.secondary : ButtonRank.primary,
            busy: _mark.running,
            onPressed: () => _onMark(done: !report.done),
          ),
        ),
        Text(
          texts.reportsMarkText,
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
        ActionError(action: _mark, describe: reportErrorText),
      ],
    );
  }
}
