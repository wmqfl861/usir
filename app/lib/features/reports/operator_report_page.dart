// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../conversation/message_texts.dart';
import 'choose_messages_page.dart';
import 'l10n/reports_localizations.dart';
import 'operator_draft.dart';
import 'operator_receipt_page.dart';
import 'operator_subject.dart';
import 'report_parts.dart';
import 'report_texts.dart';

/// Reports a community or a private chat to the operators of servers: first
/// why, then who gets it, what they can read, and which messages go with it.
/// In its place comes the receipt once the report is sent.
class OperatorReportPage extends StatefulWidget {
  const OperatorReportPage({
    super.key,
    required this.subject,
    this.messages = const [],
  });

  /// What the user reports.
  final OperatorSubject subject;

  /// The messages that are picked already, such as the one from whose menu
  /// they came.
  final List<Evidence> messages;

  @override
  State<OperatorReportPage> createState() => _OperatorReportPageState();
}

class _OperatorReportPageState extends State<OperatorReportPage> {
  late final _draft = OperatorDraft(widget.subject, widget.messages);

  @override
  void dispose() {
    _draft.dispose();
    super.dispose();
  }

  void _onReason(ReportReason reason) {
    if (_draft.recipients == null) {
      unawaited(_draft.ask(CoreScope.of(context).reports()));
    }
    unawaited(
      openPage<void>(
        context,
        _SendPage(draft: _draft, reason: reason, onSend: () => _onSend(reason)),
      ),
    );
  }

  /// The receipt shows its number only once. So it also comes when the user
  /// has gone back to this page while the report was on its way.
  Future<void> _onSend(ReportReason reason) async {
    final receipt = await _draft.submit(
      reason,
      CoreScope.of(context).reports(),
    );
    if (receipt == null || !mounted) return;
    backToPage(context);
    unawaited(
      replacePage<void>(
        context,
        OperatorReceiptPage(subject: widget.subject, receipt: receipt),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return StepPage(
      heading: widget.subject.heading(context),
      intro: texts.reportsChoose,
      children: [
        ReasonsSection(
          onChosen: _onReason,
          footer: switch (widget.subject) {
            ReportedCommunity(isMember: true) => texts.reportsWhole,
            _ => null,
          },
        ),
      ],
    );
  }
}

/// The second page: who gets the report, what they can read, and what goes
/// with it.
class _SendPage extends StatelessWidget {
  const _SendPage({
    required this.draft,
    required this.reason,
    required this.onSend,
  });

  /// The report.
  final OperatorDraft draft;

  /// Why the user reports it.
  final ReportReason reason;

  /// Sends it.
  final VoidCallback onSend;

  /// Has the user pick messages, beginning at the one that is in the way.
  Future<void> _onChoose(BuildContext context) async {
    await openPage<void>(
      context,
      ChooseMessagesPage(
        subject: draft.subject,
        choice: draft.choice,
        first: draft.differing,
      ),
    );
    // An error may have been about the messages.
    if (context.mounted) draft.send.clear();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      draft,
      draft.choice,
      draft.comment,
      draft.send,
    ]),
    builder: (context, _) => _page(context),
  );

  Widget _page(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final OperatorDraft(:subject, :choice, :comment, :send) = draft;
    return StepPage(
      heading: texts.reportsToOperators,
      actions: [
        UsirButton(
          key: const Key('report.send'),
          label: texts.reportsSend,
          busy: send.running,
          onPressed:
              draft.recipients == null ||
                  isTooLong(comment.text, maxReportComment)
              ? null
              : onSend,
        ),
      ],
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Gaps.m,
          children: [_whoGetsIt(context), ?_switch(context)],
        ),
        if (subject.hasMessages)
          Section(
            title: texts.reportsMessages,
            footer: switch (subject) {
              ReportedCommunity(isOpen: true) => texts.reportsReadOpen,
              ReportedCommunity() => texts.reportsReadChosen,
              ReportedChat() => texts.reportsReadChat,
            },
            children: [
              SectionRow(
                key: const Key('report.messages'),
                title: texts.reportsChooseMessages,
                value: choice.count == 0
                    ? texts.reportsNoneChosen
                    : texts.reportsChosen(choice.count),
                onTap: send.running ? null : () => _onChoose(context),
              ),
            ],
          ),
        if (subject.note case final note?)
          Section(
            footer: texts.reportsReadNote,
            children: [
              SwitchRow(
                key: const Key('report.note'),
                title: texts.reportsNote,
                // In quotes, for it may read like something the app says.
                subtitle: texts.reportsNoteText(cutTo(120, oneLine(note))),
                value: draft.withNote,
                onChanged: send.running
                    ? null
                    : (withNote) => draft.withNote = withNote,
              ),
            ],
          ),
        Section(
          children: [
            SectionRow(
              title: texts.reportsReason,
              value: reason.label(context),
            ),
          ],
        ),
        ReportCommentField(
          comment: comment,
          send: send,
          advice: texts.reportsAdvice,
        ),
        if (send.error case final error?)
          ErrorNotice(
            error: error,
            text: submitErrorText(
              context,
              error,
              isRequest: subject is ReportedChat && subject.isRequest,
              messages: choice.count,
            ),
            actions: [
              if (draft.differing case final message?) ...[
                UsirButton(
                  key: const Key('report.whichOne'),
                  label: texts.reportsWhichOne,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: () => _onChoose(context),
                ),
                UsirButton(
                  key: const Key('report.takeOut'),
                  label: texts.reportsTakeOut,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: () {
                    choice.toggle(message);
                    send.clear();
                  },
                ),
              ],
            ],
          ),
      ],
    );
  }

  /// The operators who get the report as the switch stands now, each with
  /// what they learn about the user.
  Widget _whoGetsIt(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    if (draft.error case final error?) {
      return ErrorNotice(
        key: const Key('report.unknown'),
        error: error,
        text: operatorErrorText(context, error),
        actions: [
          if (error.kind != ErrorKind.invalidInput)
            UsirButton(
              key: const Key('report.again'),
              label: CommonLocalizations.of(context).commonRetry,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => draft.ask(CoreScope.of(context).reports()),
            ),
        ],
      );
    }
    final recipients = draft.recipients;
    return Section(
      title: texts.reportsRecipients,
      children: [
        if (recipients == null)
          const SizedBox(height: 120, child: PageLoading())
        else
          for (final OperatorRecipient(:kind, :serverName) in recipients)
            SectionRow(
              key: Key('report.to.${kind.name}'),
              title: kind.label(context),
              subtitle: switch (kind) {
                OperatorKind.ownServer => texts.reportsOwnOperatorText(
                  serverName,
                ),
                OperatorKind.communityServer => texts.reportsSeesServer(
                  serverName,
                  recipients.first.serverName,
                ),
                OperatorKind.peerServer => texts.reportsPeerOperatorText(
                  serverName,
                ),
                OperatorKind.directory => texts.reportsProjectText(
                  recipients.first.serverName,
                ),
              },
            ),
      ],
    );
  }

  /// Whether the other server gets the report, too; `null` where there is
  /// none that would, or nobody knows yet.
  Widget? _switch(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final kinds = [for (final to in draft.everybody) to.kind];
    final (title, text) = switch (kinds) {
      _ when kinds.contains(OperatorKind.communityServer) => (
        texts.reportsForwardCommunity,
        [
          texts.reportsForwardCommunityText,
          if (kinds.contains(OperatorKind.directory))
            texts.reportsForwardListed,
        ].join('\n'),
      ),
      _ when kinds.contains(OperatorKind.peerServer) => (
        texts.reportsForwardPeer,
        texts.reportsForwardPeerText,
      ),
      _ => (null, null),
    };
    if (title == null) return null;
    return Section(
      children: [
        SwitchRow(
          key: const Key('report.forward'),
          title: title,
          subtitle: text,
          value: draft.forward,
          onChanged: draft.send.running
              ? null
              : (forward) =>
                    draft.setForward(forward, CoreScope.of(context).reports()),
        ),
      ],
    );
  }
}

/// The row that reports a community of the user's list to the operators.
class ReportCommunityRow extends StatelessWidget {
  const ReportCommunityRow({
    super.key,
    required this.community,
    required this.readOnly,
  });

  /// The community.
  final CommunityView community;

  /// Whether nothing can be done now.
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return SectionRow(
      key: const Key('report.community'),
      title: texts.reportsCommunityRow,
      subtitle: texts.reportsCommunityRowText,
      onTap: readOnly
          ? null
          : () => openPage<void>(
              context,
              OperatorReportPage(subject: ReportedCommunity.of(community)),
            ),
    );
  }
}

/// The button that reports a community to the operators, on a page about one
/// that is not in the user's list.
class ReportCommunityButton extends StatelessWidget {
  const ReportCommunityButton({
    super.key,
    required this.subject,
    required this.readOnly,
  });

  /// The community.
  final ReportedCommunity subject;

  /// Whether nothing can be done now.
  final bool readOnly;

  @override
  Widget build(BuildContext context) => UsirButton(
    key: const Key('report.community'),
    label: ReportsLocalizations.of(context).reportsCommunityRow,
    rank: ButtonRank.plain,
    onPressed: readOnly
        ? null
        : () => openPage<void>(context, OperatorReportPage(subject: subject)),
  );
}
