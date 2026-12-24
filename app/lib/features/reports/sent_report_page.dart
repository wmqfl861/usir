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
import 'held_back_card.dart';
import 'l10n/reports_localizations.dart';
import 'operator_report_page.dart';
import 'operator_subject.dart';
import 'report_parts.dart';
import 'report_texts.dart';
import 'report_values.dart';

/// How far a report of the user's is.
extension SentReportTexts on SentReport {
  /// Whether somebody does not get it before the user has said that they are
  /// sure of them.
  bool get asksUser =>
      state != SentReportState.unanswered &&
      recipients.any(
        (recipient) => switch (recipient.delivery) {
          ReportDelivery_HeldBack(:final error) => canConfirmRecipient(error),
          _ => false,
        },
      );

  /// In words: the point of it, and what comes next.
  ({Tone tone, String title, String text}) status(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    bool any(bool Function(ReportDelivery delivery) test) =>
        recipients.any((recipient) => test(recipient.delivery));
    return switch (state) {
      SentReportState.arrived => (
        tone: Tone.success,
        title: texts.reportsArrived,
        text: texts.reportsArrivedText,
      ),
      SentReportState.unanswered => (
        tone: Tone.warning,
        title: texts.reportsUnanswered,
        text: texts.reportsUnansweredText,
      ),
      SentReportState.pending when any((to) => to is ReportDelivery_Sent) => (
        tone: Tone.info,
        title: texts.reportsOut,
        text: texts.reportsOutText,
      ),
      SentReportState.pending => (
        tone: Tone.info,
        title: texts.reportsNotOut,
        text:
            any((to) => to is ReportDelivery_HeldBack) &&
                !any((to) => to is ReportDelivery_Waiting)
            ? texts.reportsNotOutHeld
            : texts.reportsNotOutText,
      ),
    };
  }
}

/// One report that the user sent to the owner and admins of a community: how
/// far it is, to whom, and what is in it.
class SentReportPage extends StatelessWidget {
  const SentReportPage({
    super.key,
    required this.communityId,
    required this.reportId,
  });

  /// The community.
  final String communityId;

  /// The report.
  final String reportId;

  /// The user has deleted it, which leaves nothing to show.
  void _onForgotten(BuildContext context) {
    if (!context.mounted) return;
    toast(context, ReportsLocalizations.of(context).reportsForgotten);
    closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext page) => PageOfCommunity(
    communityId: communityId,
    builder: (context, community) {
      final texts = ReportsLocalizations.of(context);
      Widget frame(Widget body) => AdminPage.custom(
        community: community,
        title: texts.reportsMine,
        whileClosing: true,
        body: body,
      );
      return SentReportsValue(
        communityId: communityId,
        frame: frame,
        builder: (context, reports) {
          final report = reports
              .where((report) => report.reportId == reportId)
              .firstOrNull;
          return report == null
              ? frame(const ReportGone())
              : _Sent(
                  community: community,
                  report: report,
                  onForgotten: () => _onForgotten(page),
                );
        },
      );
    },
  );
}

class _Sent extends StatefulWidget {
  const _Sent({
    required this.community,
    required this.report,
    required this.onForgotten,
  });

  final CommunityView community;
  final SentReport report;

  /// Called once the user has deleted it. This widget is gone by then.
  final VoidCallback onForgotten;

  @override
  State<_Sent> createState() => _SentState();
}

class _SentState extends State<_Sent> {
  final _forget = UserAction();

  @override
  void dispose() {
    _forget.dispose();
    super.dispose();
  }

  /// Reports the community to the operators, with the message that this
  /// report is about.
  void _onOperators() => openPage<void>(
    context,
    OperatorReportPage(
      subject: ReportedCommunity.of(widget.community),
      messages: [
        if (widget.report.message case ChannelMessage(
          :final channel,
          :final messageId,
        ))
          (channel: channel, messageId: messageId),
      ],
    ),
  );

  Future<void> _onForget() async {
    final texts = ReportsLocalizations.of(context);
    final core = CoreScope.of(context);
    final _Sent(:community, :report, :onForgotten) = widget;
    final sure = await confirm(
      context,
      title: texts.reportsForgetSure,
      text: report.state == SentReportState.pending
          ? texts.reportsForgetPending
          : texts.reportsForgetText,
      confirmLabel: texts.reportsForget,
      danger: true,
    );
    if (!sure || !mounted) return;
    final forgotten = await _forget.run(
      () => withCommunity(
        core,
        community.communityId,
        (community) => community.dismissReport(reportId: report.reportId),
      ),
    );
    if (forgotten) onForgotten();
  }

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final community = widget.community;
    final report = widget.report;
    final (:tone, :title, :text) = report.status(context);
    final unanswered = report.state == SentReportState.unanswered;
    // The owner has nobody above them to report their own community to.
    final toOperators = community.role == CommunityRole.owner
        ? null
        : UsirButton(
            key: const Key('report.instead'),
            label: texts.reportsCommunityRow,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: _onOperators,
          );
    return AdminPage(
      community: community,
      title: texts.reportsMine,
      whileClosing: true,
      children: [
        NoticeCard(
          key: const Key('report.status'),
          tone: tone,
          title: title,
          text: unanswered && toOperators != null
              ? '$text\n${texts.reportsInstead}'
              : text,
          actions: [if (unanswered) ?toOperators],
        ),
        if (!unanswered)
          for (final ReportRecipient(:person, :delivery) in report.recipients)
            if (delivery case ReportDelivery_HeldBack(:final error))
              HeldBackCard(
                key: Key('report.held.${person.handle}'),
                communityId: community.communityId,
                person: person,
                error: error,
              ),
        // Only the operators can do more than take somebody out.
        if (report.reason == ReportReason.minors && !unanswered)
          if (toOperators case final button?)
            NoticeCard(
              key: const Key('report.minors'),
              title: texts.reportsMinorsOperators,
              text: texts.reportsMinorsOperatorsText,
              actions: [button],
            ),
        Section(
          title: texts.reportsGoesTo,
          children: [
            for (final ReportRecipient(:person, :delivery) in report.recipients)
              ReportPersonRow(
                community: community,
                person: person,
                subtitle: switch (delivery) {
                  ReportDelivery_Waiting() => texts.reportsNotOut,
                  ReportDelivery_Sent() => texts.reportsSent,
                  ReportDelivery_Arrived() => texts.reportsHasIt,
                  ReportDelivery_HeldBack() => texts.reportsHeldBack,
                },
              ),
          ],
        ),
        ReportedSection(
          community: community,
          reported: report.reported,
          message: report.message,
        ),
        ReportSection(
          reason: report.reason,
          comment: report.comment,
          sentAtMs: report.sentAtMs,
        ),
        UsirButton(
          key: const Key('report.forget'),
          label: texts.reportsForget,
          rank: ButtonRank.plain,
          danger: true,
          onPressed: _onForget,
        ),
        ActionError(action: _forget, describe: reportErrorText),
      ],
    );
  }
}
