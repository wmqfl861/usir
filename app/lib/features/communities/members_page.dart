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
class MembersPage extends StatefulWidget {
  const MembersPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<MembersPage> createState() => _MembersPageState();
}

class _MembersPageState extends State<MembersPage> {
  final _find = TextEditingController();

  @override
  void dispose() {
    _find.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: widget.communityId,
    membersOnly: true,
    builder: (context, community) => UsirPage.custom(
      title: CommunitiesLocalizations.of(context).communitiesMembers,
      body: MembersValue(
        communityId: widget.communityId,
        builder: (context, members) => ListenableBuilder(
          listenable: _find,
          builder: (context, _) => ContentWidth(
            child: Column(
              children: [
                _field(context, community),
                Expanded(child: _list(context, community, members)),
              ],
            ),
          ),
        ),
      ),
    ),
  );

  Widget _field(BuildContext context, CommunityView community) {
    final texts = CommunitiesLocalizations.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, Gaps.s),
      child: TextField(
        key: const Key('members.find'),
        controller: _find,
        textInputAction: TextInputAction.search,
        decoration: InputDecoration(
          hintText: community.role == CommunityRole.member
              ? texts.communitiesFindMember
              : texts.communitiesFindMemberOrId,
          prefixIcon: const Icon(Icons.search),
          suffixIcon: _find.text.isEmpty
              ? null
              : IconButton(
                  key: const Key('members.clear'),
                  tooltip: texts.communitiesFindClear,
                  icon: const Icon(Icons.close),
                  onPressed: _find.clear,
                ),
        ),
      ),
    );
  }

  Widget _list(
    BuildContext context,
    CommunityView community,
    List<MemberEntry> members,
  ) {
    final texts = CommunitiesLocalizations.of(context);
    final words = _find.text.trim().toLowerCase();
    final (team, others, invited) = (
      <MemberEntry>[],
      <MemberEntry>[],
      <MemberEntry>[],
    );
    for (final member in members) {
      if (!_fits(member, words)) continue;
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

  /// Whether [member] is one that the user may look for with [words]. Only
  /// the owner and the admins have the account IDs.
  bool _fits(MemberEntry member, String words) =>
      words.isEmpty ||
      (member.displayName?.toLowerCase().contains(words) ?? false) ||
      (member.userId?.contains(words) ?? false);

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
                    communityId: widget.communityId,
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
