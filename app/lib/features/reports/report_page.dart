// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../conversation/message_texts.dart';
import '../conversation/quote_block.dart';
import 'l10n/reports_localizations.dart';
import 'operator_report_page.dart';
import 'operator_subject.dart';
import 'report_parts.dart';
import 'report_texts.dart';
import 'sent_report_page.dart';

/// Whom or what the user reports to the owner and admins of a community.
@immutable
sealed class ReportSubject {
  const ReportSubject();

  /// What the core library calls it.
  ReportTarget get target;

  /// What the page is called on which the user reports it.
  String heading(BuildContext context);
}

/// A member, or somebody who was one.
final class ReportedMember extends ReportSubject {
  const ReportedMember({required this.handle, this.name});

  /// Their handle, as in [MemberEntry.handle].
  final String handle;

  /// The nickname, if this phone knows it.
  final String? name;

  @override
  ReportTarget get target => ReportTarget.member(handle: handle);

  @override
  String heading(BuildContext context) =>
      ReportsLocalizations.of(context)
          .reportsMember(cutTo(16, memberName(context, name)));
}

/// A message in a channel, and with it whoever sent it.
final class ReportedMessage extends ReportSubject {
  const ReportedMessage({required this.channel, required this.message});

  /// The channel.
  final ChannelView channel;

  /// The message.
  final MessageView message;

  @override
  ReportTarget get target => ReportTarget.message(
    message: ChannelMessage(channel: channel.key, messageId: message.messageId),
  );

  @override
  String heading(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return channel.kind == ChannelKind.files
        ? texts.reportsFile
        : texts.reportsMessage;
  }
}

/// Opens the page on which the user reports [message] in [channel] of
/// [community]: to its owner and admins or, once the user is out of it, to
/// the operators.
Future<void> reportMessage(
  BuildContext context, {
  required CommunityView community,
  required ChannelView channel,
  required MessageView message,
}) {
  final subject = ReportedCommunity.of(community);
  return openPage<void>(
    context,
    subject.isMember
        ? ReportPage(
            community: community,
            subject: ReportedMessage(channel: channel, message: message),
          )
        : OperatorReportPage(
            subject: subject,
            messages: [(channel: channel.key, messageId: message.messageId)],
          ),
  );
}

/// Reports somebody or something to the owner and admins of a community:
/// first why, then who gets it. In its place comes the page about the report
/// once that is sent.
class ReportPage extends StatelessWidget {
  const ReportPage({super.key, required this.community, required this.subject});

  /// The community.
  final CommunityView community;

  /// Whom or what the user reports.
  final ReportSubject subject;

  @override
  Widget build(BuildContext context) => OpenedCommunity(
    communityId: community.communityId,
    frame: (body) =>
        UsirPage.custom(title: subject.heading(context), body: body),
    builder: (context, opened) =>
        _Reasons(community: community, opened: opened, subject: subject),
  );
}

/// The first page: why.
class _Reasons extends StatefulWidget {
  const _Reasons({
    required this.community,
    required this.opened,
    required this.subject,
  });

  final CommunityView community;
  final Community opened;
  final ReportSubject subject;

  @override
  State<_Reasons> createState() => _ReasonsState();
}

class _ReasonsState extends State<_Reasons> {
  /// What the user adds. It stays when they go back to choose another
  /// reason.
  final _comment = TextEditingController();

  /// Who gets the report; `null` until that is known.
  List<ReportPerson>? _recipients;
  UsirError? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _ask() async {
    try {
      final recipients = await widget.opened.reportRecipients(
        target: widget.subject.target,
      );
      if (mounted) setState(() => _recipients = recipients);
    } on UsirError catch (error) {
      if (mounted) setState(() => _error = error);
    }
  }

  void _again() {
    setState(() => _error = null);
    unawaited(_ask());
  }

  Future<void> _onReason(ReportReason reason) async {
    final id = widget.community.communityId;
    final sent = await openPage<String>(
      context,
      _SendPage(
        communityId: id,
        subject: widget.subject,
        reason: reason,
        comment: _comment,
        recipients: _recipients!,
      ),
    );
    if (sent == null || !mounted) return;
    unawaited(
      replacePage<void>(
        context,
        SentReportPage(communityId: id, reportId: sent),
      ),
    );
  }

  /// Reports the community to the operators, with the message that the user
  /// wanted to report.
  void _onInstead() => replacePage<void>(
    context,
    OperatorReportPage(
      subject: ReportedCommunity.of(widget.community),
      messages: [
        if (widget.subject case ReportedMessage(:final channel, :final message))
          (channel: channel.key, messageId: message.messageId),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final heading = widget.subject.heading(context);
    final recipients = _recipients;
    if (recipients == null) {
      return UsirPage.custom(
        title: heading,
        body: switch (_error) {
          null => const PageLoading(),
          final error => PageError(
            error: error,
            text: reportErrorText(context, error),
            onRetry: _again,
          ),
        },
      );
    }
    final owns = widget.community.role == CommunityRole.owner;
    return StepPage(
      heading: heading,
      intro: recipients.isEmpty ? null : texts.reportsChoose,
      children: [
        if (widget.subject case ReportedMessage(:final message))
          _Said(message: message),
        if (recipients.isEmpty)
          NoticeCard(
            key: const Key('report.nobody'),
            title: texts.reportsNobody,
            text: owns
                ? texts.reportsNobodyOwner
                : '${texts.reportsNobodyText}\n${texts.reportsInstead}',
            actions: [
              if (!owns)
                UsirButton(
                  key: const Key('report.instead'),
                  label: texts.reportsCommunityRow,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: _onInstead,
                ),
            ],
          )
        else
          ReasonsSection(onChosen: _onReason),
      ],
    );
  }
}

/// The start of the message that the user reports.
class _Said extends StatelessWidget {
  const _Said({required this.message});

  final MessageView message;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: QuoteBlock(
      title: switch (message.sender) {
        null => null,
        final sender => memberName(context, sender.name),
      },
      text: contentOnOneLine(context, message.content),
    ),
  );
}

/// The second page: what the user wants to add, and who gets the report. It
/// closes with the ID of the report once that is sent.
class _SendPage extends StatefulWidget {
  const _SendPage({
    required this.communityId,
    required this.subject,
    required this.reason,
    required this.comment,
    required this.recipients,
  });

  final String communityId;
  final ReportSubject subject;
  final ReportReason reason;
  final TextEditingController comment;
  final List<ReportPerson> recipients;

  @override
  State<_SendPage> createState() => _SendPageState();
}

class _SendPageState extends State<_SendPage> {
  final _send = UserAction();

  @override
  void dispose() {
    _send.dispose();
    super.dispose();
  }

  Future<void> _onSend() async {
    final core = CoreScope.of(context);
    final comment = widget.comment.text.trim();
    String? id;
    final sent = await _send.run(() async {
      final report = await withCommunity(
        core,
        widget.communityId,
        (community) => community.report(
          target: widget.subject.target,
          reason: widget.reason,
          comment: comment.isEmpty ? null : comment,
        ),
      );
      id = report.reportId;
    });
    if (sent && mounted) closePageOf(context, id);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.comment, _send]),
    builder: (context, _) => _page(context),
  );

  Widget _page(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return StepPage(
      heading: texts.reportsToAdmins,
      intro: texts.reportsToAdminsText,
      actions: [
        UsirButton(
          key: const Key('report.send'),
          label: texts.reportsSend,
          busy: _send.running,
          onPressed: isTooLong(widget.comment.text, maxReportComment)
              ? null
              : _onSend,
        ),
      ],
      children: [
        if (widget.subject is ReportedMessage) Text(texts.reportsNamesMessage),
        Section(
          title: texts.reportsRecipients,
          children: [
            for (final role in const [CommunityRole.owner, CommunityRole.admin])
              if (_namesOf(context, role) case final names
                  when names.isNotEmpty)
                SectionRow(
                  key: Key('report.to.${role.name}'),
                  title: roleText(context, role),
                  subtitle: names,
                ),
          ],
        ),
        Section(
          children: [
            SectionRow(
              title: texts.reportsReason,
              value: widget.reason.label(context),
            ),
          ],
        ),
        ReportCommentField(comment: widget.comment, send: _send),
        if (_send.error case final error?)
          ErrorNotice(error: error, text: reportErrorText(context, error)),
      ],
    );
  }

  /// The names of those with [role] who get the report.
  String _namesOf(BuildContext context, CommunityRole role) => [
    for (final person in widget.recipients)
      if (person.role == role) memberName(context, person.displayName),
  ].join(ReportsLocalizations.of(context).reportsComma);
}
