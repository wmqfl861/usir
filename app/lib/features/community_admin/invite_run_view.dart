// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'invite_problem.dart';
import 'invite_runs.dart';
import 'l10n/community_admin_localizations.dart';
import 'waiting_page.dart';

/// How far the invitations of somebody are, or what came of them, with what
/// the user can do about it.
class InviteRunView extends StatelessWidget {
  const InviteRunView({
    super.key,
    required this.order,
    required this.run,
    this.name,
    required this.sent,
    this.goesOn,
  });

  /// Whom the user invited into what.
  final InviteOrder order;

  /// What came of it so far.
  final InviteRun run;

  /// What the user knows them by.
  final String? name;

  /// What to say when every invitation is out.
  final String sent;

  /// Whether this phone goes on by itself, when a list of the core library
  /// says so. Without it that follows from why the invitations stopped.
  final bool? goesOn;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final runs = InviteRuns.of(context);
    if (run.running) return _Progress(run: run, isInLine: runs.isInLine(run));
    if (run.complete) return NoticeCard(tone: Tone.success, text: sent);

    void again() => runs.start(order);
    // An application is over once the applicant is in. What is missing then
    // goes out from the list of unfinished invitations.
    final isOver = order.kind == InviteKind.approval && run.entered;
    final rest = UsirButton(
      key: const Key('invite.rest'),
      label: isOver ? texts.adminWaiting : texts.adminGoOn,
      rank: ButtonRank.plain,
      expand: false,
      onPressed: isOver
          ? () => openPage<void>(
              context,
              WaitingPage(communityId: order.communityId),
            )
          : again,
    );
    final error = run.problem;
    if (error == null) {
      return NoticeCard(text: texts.adminStopped, actions: [rest]);
    }
    final problem = InviteProblem.of(
      context,
      run.entered ? InviteKind.completion : order.kind,
      error,
    );
    if (goesOn ?? run.entered && problem.goesOn) {
      return NoticeCard(
        title: texts.adminPartly,
        text: [?problem.pause, texts.adminPartlyGoesOn].join('\n'),
      );
    }
    if (isOver) {
      return NoticeCard(
        tone: problem.tone,
        title: problem.title,
        text: problem.text,
        actions: [if (problem.canHelp) rest],
      );
    }
    return InviteProblemCard(
      problem: problem,
      communityId: order.communityId,
      userId: order.userId,
      name: name,
      onAgain: again,
    );
  }
}

class _Progress extends StatelessWidget {
  const _Progress({required this.run, required this.isInLine});

  final InviteRun run;

  /// Whether the invitations of others go first.
  final bool isInLine;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final progress = run.progress;
    final total = progress?.total;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        ProgressLine(
          label: switch (progress?.stage) {
            'space' => texts.adminSendingSpace,
            'channels' => texts.adminSendingChannels,
            'rate_limited' => texts.adminSendingWait,
            _ => isInLine ? texts.adminInLine : texts.adminPreparing,
          },
          value: isInLine ? 0 : run.part,
          detail: progress == null || total == null
              ? null
              : texts.adminSendingCount(progress.done.toInt(), total.toInt()),
        ),
        UsirButton(
          key: const Key('invite.stop'),
          label: texts.adminStop,
          rank: ButtonRank.secondary,
          onPressed: run.canStop ? run.stop : null,
        ),
      ],
    );
  }
}
