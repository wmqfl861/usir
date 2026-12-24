// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../messages/chat_actions.dart';
import '../messages/chat_texts.dart';
import '../messages/l10n/messages_localizations.dart';
import '../messages/lookups.dart';
import 'l10n/reports_localizations.dart';
import 'operator_subject.dart';
import 'report_texts.dart';

/// What became of a report to the operators of servers: its number, who got
/// it, and what the server found of the messages that went with it. The app
/// does not keep any of that.
class OperatorReceiptPage extends StatelessWidget {
  const OperatorReceiptPage({
    super.key,
    required this.subject,
    required this.receipt,
  });

  /// What the user reported.
  final OperatorSubject subject;

  /// What the server answered.
  final OperatorReceipt receipt;

  @override
  Widget build(BuildContext context) => switch (subject) {
    ReportedCommunity() => _page(context),
    ReportedChat(:final chat) => ChatValue(
      chatId: chat.chatId,
      builder: (context, chat, {required loaded}) =>
          _page(context, chat: chat == null || chat.blocked ? null : chat),
    ),
  };

  /// With the [chat] whose peer the user can still block.
  Widget _page(BuildContext context, {ChatSummary? chat}) {
    final texts = ReportsLocalizations.of(context);
    return StepPage(
      heading: texts.reportsSubmitted,
      intro: texts.reportsSubmittedText,
      actions: [
        UsirButton(
          key: const Key('receipt.done'),
          label: CommonLocalizations.of(context).commonDone,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        Section(
          footer: texts.reportsNumberText,
          children: [
            CopyRow(
              key: const Key('receipt.number'),
              title: texts.reportsNumber,
              value: receipt.reportId,
            ),
          ],
        ),
        if (chat != null) _StillThere(chat: chat),
        Section(
          title: texts.reportsWentTo,
          children: [
            for (final OperatorRecipient(:kind, :serverName)
                in receipt.recipients)
              SectionRow(
                key: Key('receipt.to.${kind.name}'),
                title: kind.label(context),
                // Nobody has to name the server of the directory.
                subtitle: serverName.isEmpty ? null : serverName,
              ),
          ],
        ),
        if (receipt.messages.isNotEmpty)
          Section(
            title: texts.reportsIncluded,
            children: [
              for (final result in EvidenceResult.values)
                if (receipt.messages.where((m) => m.result == result).length
                    case final count when count > 0)
                  SectionRow(
                    key: Key('receipt.${result.name}'),
                    title: switch (result) {
                      EvidenceResult.verified => texts.reportsVerified(count),
                      EvidenceResult.failed => texts.reportsFailed(count),
                      EvidenceResult.notFound => texts.reportsNotHeld(count),
                      EvidenceResult.unverified => texts.reportsUnverified(
                        count,
                      ),
                    },
                    subtitle: switch (result) {
                      EvidenceResult.verified => texts.reportsVerifiedText,
                      EvidenceResult.failed => texts.reportsFailedText,
                      EvidenceResult.notFound => texts.reportsNotHeldText,
                      EvidenceResult.unverified => texts.reportsUnverifiedText,
                    },
                  ),
            ],
          ),
      ],
    );
  }
}

/// Says that the report does not keep the other person away, and offers to
/// block them.
class _StillThere extends StatefulWidget {
  const _StillThere({required this.chat});

  final ChatSummary chat;

  @override
  State<_StillThere> createState() => _StillThereState();
}

class _StillThereState extends State<_StillThere> {
  final _block = UserAction();

  @override
  void dispose() {
    _block.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return ListenableBuilder(
      listenable: _block,
      builder: (context, _) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.m,
        children: [
          NoticeCard(
            title: texts.reportsStillThere,
            text: texts.reportsStillThereText,
            actions: [
              UsirButton(
                key: const Key('receipt.block'),
                label: MessagesLocalizations.of(context).messagesBlock,
                rank: ButtonRank.plain,
                danger: true,
                expand: false,
                busy: _block.running,
                onPressed: () => blockPeer(context, _block, widget.chat),
              ),
            ],
          ),
          if (_block.error case final error?)
            ErrorNotice(error: error, text: chatErrorText(context, error)),
        ],
      ),
    );
  }
}
