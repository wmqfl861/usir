// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import '../communities/members_page.dart';
import 'admin_page.dart';
import 'applications_page.dart';
import 'bans_page.dart';
import 'changes.dart';
import 'file_usage_page.dart';
import 'invite_page.dart';
import 'l10n/community_admin_localizations.dart';
import 'mute_page.dart';
import 'waiting_page.dart';

/// What the owner and the admins of a community look after. It offers what
/// the user's role allows, and nothing else.
class ManagePage extends StatelessWidget {
  const ManagePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunityAdminLocalizations.of(context);
      if (community.role == CommunityRole.member) {
        return AdminPage.custom(
          community: community,
          title: texts.adminManage,
          body: const NotAllowed(),
        );
      }
      final actions = community.actions;
      final waiting = waitingCount(community);
      return AdminPage(
        community: community,
        title: texts.adminManage,
        children: [
          ...rejectionNotices(community),
          Section(
            children: [
              if (actions.contains(CommunityAction.reviewApplications))
                SectionRow(
                  key: const Key('manage.applications'),
                  title: texts.adminApplications,
                  trailing: community.applications == 0
                      ? null
                      : CountBadge(
                          count: community.applications,
                          semanticLabel: CommunitiesLocalizations.of(context)
                              .communitiesToReview(community.applications),
                        ),
                  onTap: () => openPage<void>(
                    context,
                    ApplicationsPage(communityId: communityId),
                  ),
                ),
              if (waiting > 0)
                SectionRow(
                  key: const Key('manage.waiting'),
                  title: texts.adminWaiting,
                  trailing: CountBadge(
                    count: waiting,
                    semanticLabel: texts.adminWaitingCount(waiting),
                  ),
                  onTap: () => openPage<void>(
                    context,
                    WaitingPage(communityId: communityId),
                  ),
                ),
              if (actions.contains(CommunityAction.invite))
                SectionRow(
                  key: const Key('manage.invite'),
                  title: texts.adminInvite,
                  subtitle: texts.adminInviteRowText,
                  onTap: () => openPage<void>(
                    context,
                    InvitePage(communityId: communityId),
                  ),
                ),
            ],
          ),
          Section(
            children: [
              SectionRow(
                key: const Key('manage.members'),
                title: CommunitiesLocalizations.of(context).communitiesMembers,
                subtitle: texts.adminMembersRowText(community.role.name),
                onTap: () => openPage<void>(
                  context,
                  MembersPage(communityId: communityId),
                ),
              ),
              if (actions.contains(CommunityAction.muteAll))
                SectionRow(
                  key: const Key('manage.mute'),
                  title: texts.adminMute,
                  subtitle: texts.adminMuteRowText,
                  value: isMutedAll(community) ? texts.adminMuteAllOn : null,
                  onTap: () => openPage<void>(
                    context,
                    MutePage(communityId: communityId),
                  ),
                ),
              if (actions.contains(CommunityAction.manageBans))
                SectionRow(
                  key: const Key('manage.bans'),
                  title: texts.adminBans,
                  subtitle: texts.adminBansRowText,
                  onTap: () => openPage<void>(
                    context,
                    BansPage(communityId: communityId),
                  ),
                ),
            ],
          ),
          if (actions.contains(CommunityAction.manageFiles))
            Section(
              children: [
                SectionRow(
                  key: const Key('manage.files'),
                  title: texts.adminFileUsage,
                  subtitle: texts.adminFileUsageRowText,
                  onTap: () => openPage<void>(
                    context,
                    FileUsagePage(communityId: communityId),
                  ),
                ),
              ],
            ),
        ],
      );
    },
  );
}

/// The way to the [ManagePage] from the profile of [community], with how much
/// waits there. For the owner and the admins.
class ManageRow extends StatelessWidget {
  const ManageRow({super.key, required this.community});

  /// The community.
  final CommunityView community;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final count = community.applications + waitingCount(community);
    return SectionRow(
      key: const Key('profile.manage'),
      title: texts.adminManage,
      trailing: count == 0
          ? null
          : CountBadge(count: count, semanticLabel: texts.adminToDo(count)),
      onTap: () => openPage<void>(
        context,
        ManagePage(communityId: community.communityId),
      ),
    );
  }
}
