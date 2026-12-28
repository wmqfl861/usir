// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../messages/chat_texts.dart';
import '../messages/nameless_note.dart';
import '../reports/operator_report_page.dart';
import 'channels_page.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';
import 'preview_page.dart';

/// The page of a community that the user is not in: where they are with it,
/// why, and what they can do now.
///
/// Of a community that the user is only invited to, everything here is what
/// the other side wrote, and nothing is fetched from there: the invitation
/// can come from anybody.
class OutsidePage extends StatelessWidget {
  const OutsidePage({
    super.key,
    required this.community,
    required this.readOnly,
    required this.loggedIn,
    required this.join,
    required this.leave,
    required this.block,
    required this.delete,
    required this.onAccept,
    required this.onDecline,
    required this.onBlock,
    required this.onWithdraw,
    required this.onDelete,
  });

  /// The community.
  final CommunityView community;

  /// Whether the account can only be read, so that the user cannot get in.
  final bool readOnly;

  /// Whether this phone is logged in, which is all that it takes to be done
  /// with the community.
  final bool loggedIn;

  /// Accepting the invitation.
  final UserAction join;

  /// Declining the invitation, or withdrawing the application.
  final UserAction leave;

  /// Blocking who sent the invitation.
  final UserAction block;

  /// Deleting what the phone has of the community.
  final UserAction delete;

  final VoidCallback onAccept;
  final VoidCallback onDecline;

  /// Blocks who sent the invitation, and declines it.
  final ValueChanged<CommunityInviter> onBlock;
  final VoidCallback onWithdraw;
  final VoidCallback onDelete;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final invited = community.state is CommunityState_Invited;
    final description = community.description?.trim() ?? '';
    return UsirPage(
      title: texts.communitiesCommunity,
      banner: const AccountBanner(),
      children: [
        CommunityHeader(community: community),
        CommunityStanding(community: community),
        if (invited)
          NoticeCard(
            key: const Key('outside.unchecked'),
            tone: Tone.warning,
            title: texts.communitiesUnchecked,
            text: texts.communitiesUncheckedText,
          ),
        if (description.isNotEmpty)
          CommunityDescription(
            title: invited
                ? texts.communitiesTheirDescription
                : texts.communitiesDescription,
            text: description,
          ),
        if (_rows(context) case final rows when rows.isNotEmpty)
          Section(children: rows),
        if (community.wasIn)
          Section(
            children: [
              SectionRow(
                key: const Key('outside.kept'),
                title: texts.communitiesKeptOpen,
                onTap: () => openPage<void>(
                  context,
                  ChannelsPage(communityId: community.communityId),
                ),
              ),
            ],
          ),
        ListenableBuilder(
          listenable: Listenable.merge([join, leave, block, delete]),
          builder: (context, _) => Column(
            spacing: Gaps.m,
            children: [
              if (join.error ?? leave.error ?? delete.error case final error?)
                ErrorNotice(
                  error: error,
                  text: communityErrorText(context, error),
                )
              else if (block.error case final error?)
                ErrorNotice(error: error, text: chatErrorText(context, error)),
              ..._buttons(context),
            ],
          ),
        ),
        Section(
          children: [
            ReportCommunityRow(community: community, readOnly: readOnly),
          ],
        ),
      ],
    );
  }

  List<Widget> _rows(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return [
      if (community.invitedBy case final inviter?)
        SectionRow(
          key: const Key('outside.inviter'),
          title: texts.communitiesInviter,
          value: inviterName(context, inviter),
        ),
      if (community.joinMode case final mode?
          when community.state is CommunityState_Invited ||
              community.state is CommunityState_Applied)
        SectionRow(
          title: texts.communitiesJoinMode,
          value: mode.label(context),
          subtitle: mode.mark(context),
        ),
      if (community.sinceMs case final since?)
        SectionRow(
          title: texts.communitiesWhen,
          value: fullTime(context, DateTime.fromMillisecondsSinceEpoch(since)),
        ),
    ];
  }

  List<Widget> _buttons(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    Widget again(String label) => UsirButton(
      key: const Key('outside.again'),
      label: label,
      onPressed: readOnly ? null : () => _again(context),
    );
    // One thing at a time.
    final busy =
        join.running || leave.running || block.running || delete.running;
    final mayJoin = !readOnly && !busy;
    final mayLeave = loggedIn && !busy;
    final deletes = UsirButton(
      key: const Key('outside.delete'),
      label: texts.communitiesDelete,
      rank: ButtonRank.plain,
      danger: true,
      busy: delete.running,
      onPressed: mayLeave ? onDelete : null,
    );
    return switch (community.state) {
      CommunityState_Invited() => [
        NamelessNote(
          text: texts.communitiesOwnNameless(memberName(context, null)),
          readOnly: !mayJoin,
          child: UsirButton(
            key: const Key('outside.accept'),
            label: texts.communitiesAccept,
            busy: join.running,
            onPressed: mayJoin ? onAccept : null,
          ),
        ),
        UsirButton(
          key: const Key('outside.decline'),
          label: texts.communitiesDecline,
          rank: ButtonRank.secondary,
          busy: leave.running,
          onPressed: mayLeave ? onDecline : null,
        ),
        if (community.invitedBy case final inviter?)
          UsirButton(
            key: const Key('outside.block'),
            label: texts.communitiesBlockInviter,
            rank: ButtonRank.plain,
            danger: true,
            busy: block.running,
            onPressed: mayLeave ? () => onBlock(inviter) : null,
          ),
      ],
      CommunityState_Applied() => [
        UsirButton(
          key: const Key('outside.withdraw'),
          label: texts.communitiesWithdraw,
          rank: ButtonRank.secondary,
          busy: leave.running,
          onPressed: loggedIn ? onWithdraw : null,
        ),
      ],
      CommunityState_Rejected() => [
        again(texts.communitiesApplyAgain),
        deletes,
      ],
      // Nobody tells the phone when a ban is lifted.
      CommunityState_JoinUndone() ||
      CommunityState_Banned() => [again(texts.communitiesTryAgain), deletes],
      CommunityState_Left() => [
        again(
          community.wasIn ? texts.communitiesJoinAgain : texts.communitiesJoin,
        ),
        deletes,
      ],
      // While a server blocks it, the page for joining says which one does.
      CommunityState_Removed() ||
      CommunityState_Blocked() => [again(texts.communitiesJoinAgain), deletes],
      CommunityState_Dissolved() => [deletes],
      CommunityState_Member() => const [],
    };
  }

  /// Goes to the page for joining, which knows how people join now.
  void _again(BuildContext context) => openPage<void>(
    context,
    CommunityPreviewPage(
      communityId: community.communityId,
      serverName: community.serverName,
    ),
  );
}

/// Where the user is with a [community] that they are not in, and why.
class CommunityStanding extends StatelessWidget {
  const CommunityStanding({super.key, required this.community});

  /// The community.
  final CommunityView community;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final wasIn = community.wasIn;
    final reason = community.reason?.trim() ?? '';
    final (tone, lines) = switch (community.state) {
      CommunityState_Invited() => (Tone.info, [texts.communitiesInvitedText]),
      CommunityState_Applied() => (Tone.info, [texts.communitiesAppliedText]),
      CommunityState_Rejected() => (
        Tone.warning,
        [
          if (reason.isNotEmpty) texts.communitiesReason(cutTo(500, reason)),
          texts.communitiesRejectedText,
        ],
      ),
      CommunityState_JoinUndone(:final limit, :final max) => (
        Tone.warning,
        [
          limit == null
              ? texts.communitiesUndoneUnknown
              : limitText(context, limit, max),
        ],
      ),
      CommunityState_Left() => (
        Tone.info,
        [wasIn ? texts.communitiesKept : texts.communitiesNotJoinedText],
      ),
      CommunityState_Removed(:final byOperator) => (
        Tone.warning,
        [
          if (byOperator) texts.communitiesByOperator,
          if (reason.isNotEmpty) texts.communitiesReason(cutTo(500, reason)),
          texts.communitiesKept,
        ],
      ),
      CommunityState_Banned(:final byOperator) => (
        Tone.warning,
        [
          if (byOperator) texts.communitiesByOperator,
          if (reason.isNotEmpty) texts.communitiesReason(cutTo(500, reason)),
          texts.communitiesBannedText,
          if (wasIn) texts.communitiesKept,
        ],
      ),
      CommunityState_Blocked(:final block) => (
        Tone.warning,
        [
          texts.communitiesByOperator,
          switch (block) {
            CommunityBlock.communityHere => texts.communitiesBlockedHere,
            CommunityBlock.serverHere => texts.communitiesBlockedServerHere(
              community.serverName,
            ),
            CommunityBlock.serverThere => texts.communitiesBlockedServerThere(
              community.serverName,
            ),
          },
          texts.communitiesBlockedText(texts.communitiesJoinAgain),
          if (wasIn) texts.communitiesKept,
        ],
      ),
      CommunityState_Dissolved() => (
        Tone.info,
        [texts.communitiesDissolvedText, if (wasIn) texts.communitiesKept],
      ),
      CommunityState_Member() => throw StateError('a member is not outside'),
    };
    return NoticeCard(
      key: const Key('outside.standing'),
      tone: tone,
      title: stateText(context, community),
      text: lines.join('\n'),
    );
  }
}
