// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'member_page.dart';
import 'member_parts.dart';

/// Everybody in a community: the owner and the admins, the members, and
/// those who are invited, with a way to find one among thousands.
class MembersPage extends StatelessWidget {
  const MembersPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) => UsirPage.custom(
      title: CommunitiesLocalizations.of(context).communitiesMembers,
      body: MembersValue(
        communityId: communityId,
        builder: (context, members) => MemberFinder(
          // Only the owner and the admins have the account IDs.
          byAccount: community.role != CommunityRole.member,
          builder: (context, field, fits) => ContentWidth(
            child: Column(
              children: [
                field,
                Expanded(child: _list(context, community, members.where(fits))),
              ],
            ),
          ),
        ),
      ),
    ),
  );

  Widget _list(
    BuildContext context,
    CommunityView community,
    Iterable<MemberEntry> members,
  ) {
    final texts = CommunitiesLocalizations.of(context);
    final (team, others, invited) = (
      <MemberEntry>[],
      <MemberEntry>[],
      <MemberEntry>[],
    );
    for (final member in members) {
      final group = member.invited
          ? invited
          : member.role == CommunityRole.member
          ? others
          : team;
      group.add(member);
    }
    if (team.isEmpty && others.isEmpty && invited.isEmpty) {
      return PagePlaceholder(
        icon: Icons.person_search_outlined,
        title: texts.communitiesNobodyFound,
      );
    }
    return CustomScrollView(
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      slivers: [
        ..._group(texts.communitiesTeamCount(team.length), team),
        ..._group(texts.communitiesOthersCount(others.length), others),
        ..._group(
          texts.communitiesInvitedCount(invited.length),
          invited,
          note: community.joinMode == JoinMode.open
              ? null
              : texts.communitiesInvitedKeys,
        ),
        SliverPadding(
          padding: EdgeInsets.only(
            bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
          ),
        ),
      ],
    );
  }

  List<Widget> _group(
    String heading,
    List<MemberEntry> members, {
    String? note,
  }) => members.isEmpty
      ? const []
      : [
          SliverToBoxAdapter(child: ListHeading(text: heading)),
          if (note != null) SliverToBoxAdapter(child: _Note(text: note)),
          SliverList.separated(
            itemCount: members.length,
            itemBuilder: (context, index) {
              final member = members[index];
              return MemberRow(
                key: Key('member.${member.handle}'),
                member: member,
                onTap: () => openPage<void>(
                  context,
                  MemberPage(
                    communityId: communityId,
                    memberId: member.handle,
                    name: member.displayName,
                  ),
                ),
              );
            },
            separatorBuilder: (context, index) => const ListRowDivider(),
          ),
        ];
}

/// An explanation below a heading of the list.
class _Note extends StatelessWidget {
  const _Note({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Gaps.l, 0, Gaps.l, Gaps.s),
    child: Text(
      text,
      style: Theme.of(context).textTheme.bodySmall!
          .copyWith(color: UsirColors.of(context).muted),
    ),
  );
}
