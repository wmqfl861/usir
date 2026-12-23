// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../messages/l10n/messages_localizations.dart';
import 'admin_page.dart';
import 'invite_run_view.dart';
import 'invite_runs.dart';
import 'kept_list.dart';
import 'l10n/community_admin_localizations.dart';
import 'person_card.dart';

/// The members of an encrypted community who have not been invited into every
/// channel yet, for the owner or an admin to send them the rest.
///
/// The user decides that for each of them. The list comes from the server,
/// which can put an account on it that nobody of the community let in, and
/// the invitations hand over the earlier messages. So the app sends nothing
/// on its own, and there is no button for all of them at once.
class WaitingPage extends StatelessWidget {
  const WaitingPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => AdminPage.custom(
        community: community,
        title: CommunityAdminLocalizations.of(context).adminWaiting,
        body: OpenedCommunity(
          communityId: communityId,
          builder: (context, opened) =>
              CoreList<WaitingMember, WaitingListDiff>(
                stream: (_) => opened.waiting(),
                arguments: [opened],
                apply: applyWaitingChange,
                builder: (context, members) => members == null
                    ? const PageLoading()
                    : _Waiting(
                        community: community,
                        members: members,
                        readOnly: readOnly,
                      ),
              ),
        ),
      ),
    ),
  );
}

class _Waiting extends StatefulWidget {
  const _Waiting({
    required this.community,
    required this.members,
    required this.readOnly,
  });

  final CommunityView community;
  final List<WaitingMember> members;
  final bool readOnly;

  @override
  State<_Waiting> createState() => _WaitingState();
}

class _WaitingState extends State<_Waiting> {
  late InviteRuns _runs;

  String get _communityId => widget.community.communityId;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _runs = InviteRuns.of(context);
  }

  @override
  void dispose() {
    _runs.forgetEnded(
      (order) =>
          order.kind == InviteKind.completion &&
          order.communityId == _communityId,
    );
    super.dispose();
  }

  InviteOrder _orderOf(WaitingMember member) => (
    kind: InviteKind.completion,
    communityId: _communityId,
    userId: member.userId,
    appliedAtMs: null,
  );

  Future<void> _onSend(WaitingMember member) async {
    final texts = CommunityAdminLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.adminWaitingSure(
        nameLine(member.displayName) ??
            MessagesLocalizations.of(context).messagesNameless,
      ),
      text: texts.adminWaitingSureText,
      confirmLabel: texts.adminWaitingSend,
    );
    if (sure && mounted) _runs.start(_orderOf(member));
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);
    final more = waitingCount(widget.community) - widget.members.length;
    return ListenableBuilder(
      listenable: _runs,
      builder: (context, _) => KeptList<WaitingMember>(
        items: widget.members,
        idOf: (member) => member.userId,
        above: [
          Text(texts.adminWaitingText, style: style),
          NoticeCard(tone: Tone.warning, text: texts.adminWaitingWho),
        ],
        builder: _member,
        below: [if (more > 0) Text(texts.adminWaitingMore(more), style: style)],
        empty: PagePlaceholder(
          icon: Icons.mark_email_read_outlined,
          title: texts.adminWaitingNone,
        ),
      ),
    );
  }

  Widget _member(
    BuildContext context,
    WaitingMember member, {
    required bool waits,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final names = {
      for (final channel in widget.community.channels)
        channel.key: channelName(context, channel.name),
    };
    final missing = [for (final key in member.channels) ?names[key]];
    return PersonCard(
      userId: member.userId,
      name: member.displayName,
      atMs: member.sinceMs,
      rows: [
        if (missing.isNotEmpty)
          PersonFact(
            title: texts.adminWaitingChannels,
            child: Wrap(
              spacing: Gaps.s,
              runSpacing: Gaps.xs,
              children: [for (final name in missing) Tag(label: name)],
            ),
          ),
      ],
      children: _below(context, member, waits: waits),
    );
  }

  List<Widget> _below(
    BuildContext context,
    WaitingMember member, {
    required bool waits,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final order = _orderOf(member);
    final run = _runs[order];
    if (!waits && (run == null || !run.running && !run.complete)) {
      return [NoticeCard(text: texts.adminWaitingGone)];
    }
    if (run != null) {
      return [
        InviteRunView(
          order: order,
          run: run,
          name: member.displayName,
          sent: texts.adminWaitingSent,
          goesOn: waits && member.continuedHere,
        ),
      ];
    }
    if (member.continuedHere) {
      return [NoticeCard(text: texts.adminPartlyGoesOn)];
    }
    return [
      if (member.identityChanged)
        NoticeCard(tone: Tone.warning, text: texts.adminWaitingChanged),
      UsirButton(
        key: Key('complete.${member.userId}'),
        label: texts.adminWaitingSend,
        rank: ButtonRank.secondary,
        onPressed: widget.readOnly ? null : () => _onSend(member),
      ),
    ];
  }
}

/// How many members of [community] have not been invited into every channel
/// yet, for the owner and the admins.
int waitingCount(CommunityView community) => [
  for (final hint in community.hints)
    if (hint case CommunityHint_MembersWaiting(:final count)) count,
].fold(0, (sum, count) => sum + count);
