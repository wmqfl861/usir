// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/navigation.dart';
import '../../shell/website.dart';
import '../account/operator_contact.dart';
import '../common/common.dart';
import '../communities/community_page.dart';
import '../communities/preview_page.dart';
import '../messages/chat_texts.dart';
import '../messages/private_chat_page.dart';
import 'handed_in_subject.dart';
import 'l10n/reports_localizations.dart';
import 'report_parts.dart';

/// What came of a report that the user handed in to the operators.
extension HandedInTexts on HandedInReport {
  /// The server that took it, that of the account.
  String get ownServer =>
      recipients
          .where((recipient) => recipient.kind == OperatorKind.ownServer)
          .firstOrNull
          ?.serverName ??
      '';

  /// In a few words.
  ({Tone tone, String title}) status(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return switch (decision?.outcome) {
      null => (tone: Tone.info, title: texts.reportsUndecided),
      OperatorOutcome.actionTaken => (
        tone: Tone.success,
        title: texts.reportsActed,
      ),
      OperatorOutcome.nothingWrong => (
        tone: Tone.info,
        title: texts.reportsNothingWrong,
      ),
      OperatorOutcome.other => (tone: Tone.info, title: texts.reportsLookedAt),
    };
  }

  /// The rest of it.
  String statusText(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final decision = this.decision;
    if (decision == null) return texts.reportsUndecidedText(ownServer);
    final time = fullTime(
      context,
      DateTime.fromMillisecondsSinceEpoch(decision.atMs),
    );
    return switch (decision.outcome) {
      OperatorOutcome.actionTaken => texts.reportsActedText(ownServer, time),
      OperatorOutcome.nothingWrong => texts.reportsNothingWrongText(
        ownServer,
        time,
      ),
      OperatorOutcome.other => texts.reportsLookedAtText(ownServer, time),
    };
  }
}

/// One report that the user handed in to the operators of servers: what came
/// of it, what the user can do about that, and what was in it.
class HandedInReportPage extends StatelessWidget {
  const HandedInReportPage({super.key, required this.report});

  /// The report, as the server had it when the list asked.
  final HandedInReport report;

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final (:tone, :title) = report.status(context);
    return UsirPage(
      title: texts.reportsOperators,
      children: [
        NoticeCard(
          key: const Key('handedIn.status'),
          tone: tone,
          title: title,
          text: report.statusText(context),
        ),
        if (report.decision != null) _disagree(context),
        Section(
          footer: texts.reportsNumberText,
          children: [
            CopyRow(
              key: const Key('handedIn.number'),
              title: texts.reportsNumber,
              value: report.reportId,
            ),
          ],
        ),
        if (report.ownServer != UsirConstants.officialServerName)
          OwnOperatorContact(server: report.ownServer),
        Section(
          title: texts.reportsReported,
          children: [_Subject(report: report)],
        ),
        ReportSection(
          reason: report.reason,
          comment: null,
          sentAtMs: report.atMs,
        ),
        OperatorsSection(
          page: 'handedIn',
          recipients: report.recipients,
          footer: report.recipients.length > 1
              ? texts.reportsOthersDecide
              : null,
        ),
      ],
    );
  }

  NoticeCard _disagree(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final server = report.ownServer;
    final isOfficial = server == UsirConstants.officialServerName;
    return NoticeCard(
      key: const Key('handedIn.disagree'),
      title: texts.reportsDisagree,
      text: isOfficial
          ? texts.reportsDisagreeOfficial
          : texts.reportsDisagreeOwn(server),
      actions: [
        if (isOfficial)
          UsirButton(
            key: const Key('handedIn.how'),
            label: texts.reportsDisagreeHow,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: () => openWebsite(context, WebsitePage.appeals),
          ),
      ],
    );
  }
}

/// What a report was about, and the way to it.
class _Subject extends StatelessWidget {
  const _Subject({required this.report});

  final HandedInReport report;

  @override
  Widget build(BuildContext context) => KnownSubjectsValue(
    builder: (context, known) {
      final subject = report.subject;
      return SectionRow(
        key: const Key('handedIn.subject'),
        leading: known?.picture(subject),
        title: known?.title(context, subject) ?? '',
        subtitle: known == null ? null : _below(context, known),
        onTap: known == null ? null : _way(context, known),
      );
    },
  );

  /// What tells it from others with the same name.
  String? _below(BuildContext context, KnownSubjects known) {
    switch (report.subject) {
      case HandedInSubject_Community(:final communityId, :final serverName):
        // Without a name the title says the server.
        return nameLine(known.community(communityId)?.name) == null
            ? null
            : serverName;
      case HandedInSubject_Chat(:final chatId):
        final chat = known.chat(chatId);
        return chat == null
            ? ReportsLocalizations.of(context).reportsNotHere
            : accountBelowName(chat);
    }
  }

  /// Opens it, where the app can.
  VoidCallback? _way(BuildContext context, KnownSubjects known) {
    switch (report.subject) {
      case HandedInSubject_Community(:final communityId, :final serverName):
        return () => openPage<void>(
          context,
          known.community(communityId)?.state is CommunityState_Member
              ? CommunityPage(communityId: communityId)
              // As with a link: another server learns that somebody looks.
              : CommunityPreviewPage(
                  communityId: communityId,
                  serverName: serverName,
                  askFirst: serverName != report.ownServer,
                ),
        );
      case HandedInSubject_Chat(:final chatId):
        final chat = known.chat(chatId);
        return chat == null
            ? null
            : () =>
                  openPage<void>(context, PrivateChatPage(chatId: chat.chatId));
    }
  }
}
