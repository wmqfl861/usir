// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../directory/directory_entry.dart';
import '../scan/scan_page.dart';
import 'community_page.dart';
import 'community_row.dart';
import 'create_page.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'past_communities_page.dart';

/// The Communities tab: the way to the public communities, the invitations,
/// then the communities that the account is in, those it is not in yet, and
/// the way to those it was in.
class CommunitiesPage extends StatelessWidget {
  const CommunitiesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return ReadOnlyValue(
      builder: (context, readOnly) {
        final create = readOnly
            ? null
            : () => openPage<void>(context, const CreateCommunityPage());
        return UsirPage.custom(
          title: texts.communitiesTitle,
          actions: [
            ScanButton(enabled: !readOnly),
            IconButton(
              key: const Key('communities.create'),
              tooltip: texts.communitiesCreate,
              icon: const Icon(Icons.add),
              onPressed: create,
            ),
          ],
          banner: const AccountBanner(),
          body: CommunitiesValue(
            builder: (context, communities) => ContentWidth(
              child: CustomScrollView(
                slivers: [
                  // Nobody joins anything on a phone that only reads.
                  if (!readOnly)
                    const SliverToBoxAdapter(child: DirectoryEntry()),
                  if (communities == null)
                    const SliverFillRemaining(
                      hasScrollBody: false,
                      child: PageLoading(),
                    )
                  else if (communities.isEmpty)
                    SliverFillRemaining(
                      hasScrollBody: false,
                      child: PagePlaceholder(
                        icon: Icons.groups_outlined,
                        title: texts.communitiesEmpty,
                        text: readOnly ? null : texts.communitiesEmptyHint,
                        action: create == null
                            ? null
                            : UsirButton(
                                key: const Key('communities.createFirst'),
                                label: texts.communitiesCreate,
                                rank: ButtonRank.secondary,
                                expand: false,
                                onPressed: create,
                              ),
                      ),
                    )
                  else
                    ..._groups(context, communities),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  List<Widget> _groups(BuildContext context, List<CommunityView> communities) {
    final texts = CommunitiesLocalizations.of(context);
    final groups = <CommunityGroup, List<CommunityView>>{};
    for (final community in communities) {
      groups.putIfAbsent(community.group, () => []).add(community);
    }
    final past = groups[CommunityGroup.past] ?? const [];
    return [
      for (final (group, heading) in [
        (CommunityGroup.invited, texts.communitiesInvitations),
        (CommunityGroup.joined, texts.communitiesJoined),
        (CommunityGroup.pending, texts.communitiesPending),
        (CommunityGroup.ended, texts.communitiesEnded),
      ])
        if (groups[group] case final group?) ...[
          SliverToBoxAdapter(child: ListHeading(text: heading)),
          CommunityRows(communities: group),
        ],
      if (past.isNotEmpty)
        SliverPadding(
          padding: const EdgeInsets.symmetric(vertical: Gaps.l),
          sliver: SliverToBoxAdapter(
            child: ListRow(
              key: const Key('communities.past'),
              leading: const RowIcon(icon: Icons.history),
              title: texts.communitiesPast,
              wholeTitle: true,
              line: TextSpan(text: texts.communitiesPastCount(past.length)),
              onTap: () => openPage(context, const PastCommunitiesPage()),
            ),
          ),
        ),
    ];
  }
}

/// The rows of [communities], as a part of a page that scrolls.
class CommunityRows extends StatelessWidget {
  const CommunityRows({super.key, required this.communities});

  /// The communities.
  final List<CommunityView> communities;

  @override
  Widget build(BuildContext context) => SliverList.separated(
    itemCount: communities.length,
    itemBuilder: (context, index) {
      final id = communities[index].communityId;
      return CommunityRow(
        key: Key('community.$id'),
        community: communities[index],
        onTap: () => openPage(context, CommunityPage(communityId: id)),
      );
    },
    separatorBuilder: (context, index) => const ListRowDivider(),
  );
}

/// Where a community stands on the Communities page.
enum CommunityGroup {
  /// The user is invited.
  invited,

  /// The user is a member.
  joined,

  /// The user wants to be a member.
  pending,

  /// The user has not been a member for some days, and did not leave.
  ended,

  /// The user was a member, or it did not come to that.
  past,
}

/// The group of a community.
extension GroupOfCommunity on CommunityView {
  /// How long an application that was turned down stays in sight, a joining
  /// that a server undid, and a community that ended for the user without
  /// their doing, unless they delete it. After that it leaves the page by
  /// itself.
  static const inSight = Duration(days: 7);

  /// Where it stands.
  CommunityGroup get group => switch (state) {
    CommunityState_Invited() => CommunityGroup.invited,
    CommunityState_Member() => CommunityGroup.joined,
    CommunityState_Applied() => CommunityGroup.pending,
    CommunityState_Rejected() || CommunityState_JoinUndone() =>
      _isNew ? CommunityGroup.pending : CommunityGroup.past,
    CommunityState_Removed() ||
    CommunityState_Banned() ||
    CommunityState_Blocked() ||
    CommunityState_Dissolved() =>
      sinceMs != null && _isNew ? CommunityGroup.ended : CommunityGroup.past,
    CommunityState_Left() => CommunityGroup.past,
  };

  bool get _isNew {
    final since = sinceMs;
    return since == null ||
        clock
                .now()
                .difference(DateTime.fromMillisecondsSinceEpoch(since))
                .compareTo(inSight) <
            0;
  }
}
