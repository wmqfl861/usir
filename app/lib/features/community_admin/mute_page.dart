// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../communities/community_value.dart';
import '../communities/member_page.dart';
import '../communities/member_parts.dart';
import 'admin_page.dart';
import 'changes.dart';
import 'l10n/community_admin_localizations.dart';

/// Who may not write in a community: everybody but the owner and the admins,
/// with a switch, or one member at a time, each until some time. For the
/// owner and the admins.
class MutePage extends StatelessWidget {
  const MutePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => AdminPage.custom(
        community: community,
        title: CommunityAdminLocalizations.of(context).adminMute,
        body: community.actions.contains(CommunityAction.muteAll)
            ? MembersValue(
                communityId: communityId,
                builder: (context, members) =>
                    _page(context, community, members, readOnly: readOnly),
              )
            : const NotAllowed(),
      ),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community,
    List<MemberEntry> members, {
    required bool readOnly,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final now = clock.now().millisecondsSinceEpoch;
    final muted = [
      for (final member in members)
        if ((member.mutedUntilMs ?? 0) > now) member,
    ];
    return ContentWidth(
      child: CustomScrollView(
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, Gaps.s),
            sliver: SliverToBoxAdapter(
              child: Section(
                children: [
                  CommunitySwitch(
                    key: const Key('mute.all'),
                    community: community,
                    part: CommunityPart.muteAll,
                    title: texts.adminMuteAll,
                    subtitle: texts.adminMuteAllText,
                    value: isMutedAll(community),
                    change: (muted) => CommunityChange.muteAll(muted: muted),
                    readOnly: readOnly,
                  ),
                ],
              ),
            ),
          ),
          SliverToBoxAdapter(
            child: ListHeading(
              text: muted.isEmpty
                  ? texts.adminMutedNone
                  : texts.adminMutedCount(muted.length),
            ),
          ),
          SliverList.separated(
            itemCount: muted.length,
            itemBuilder: (context, index) {
              final member = muted[index];
              return MemberRow(
                key: Key('muted.${member.handle}'),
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
          SliverPadding(
            padding: EdgeInsets.only(
              bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
            ),
          ),
        ],
      ),
    );
  }
}

/// Whether only the owner and the admins of [community] can write now.
bool isMutedAll(CommunityView community) =>
    community.hints.any((hint) => hint is CommunityHint_MutedAll);
