// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../communities/community_parts.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import '../communities/members_page.dart';
import '../reports/l10n/reports_localizations.dart';
import '../reports/received_reports_page.dart';
import '../reports/report_values.dart';
import 'admin_page.dart';
import 'applications_page.dart';
import 'bans_page.dart';
import 'changes.dart';
import 'closing_page.dart';
import 'dissolve_page.dart';
import 'file_usage_page.dart';
import 'invite_page.dart';
import 'l10n/community_admin_localizations.dart';
import 'mute_page.dart';
import 'settings_section.dart';
import 'transfer_page.dart';
import 'waiting_page.dart';

/// What the owner and the admins of a community look after. It offers what
/// the user's role allows, and nothing else.
///
/// It closes once the user has handed the community over or dissolved it,
/// with true when it is dissolved.
class ManagePage extends StatelessWidget {
  const ManagePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  /// Opens [page], after which there may be nothing left to manage.
  Future<void> _openLast(
    BuildContext context,
    Widget page, {
    required bool dissolves,
  }) async {
    final done = await openPage<bool>(context, page);
    if ((done ?? false) && context.mounted) closePageOf(context, dissolves);
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (_, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      // The rows are gone once the community is no longer the user's: what
      // comes after that goes by the context of the page.
      builder: (_, community) => _page(context, community, readOnly: readOnly),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) {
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
      whileClosing: true,
      children: [
        if (community.dissolvesAtMs case final dissolvesAtMs?)
          ClosingNotice.inside(
            key: const Key('manage.closing'),
            dissolvesAtMs: dissolvesAtMs,
            onWhy: whyClosing(context, community),
          ),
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
            _reports(context),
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
        // Nobody has a say over them while it is being closed.
        if (community.dissolvesAtMs == null)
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
        if (SettingsSection.hasAny(community))
          SettingsSection(community: community, readOnly: readOnly),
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
        if (actions.contains(CommunityAction.transfer) ||
            actions.contains(CommunityAction.dissolve))
          Section(
            children: [
              if (actions.contains(CommunityAction.transfer))
                SectionRow(
                  key: const Key('manage.transfer'),
                  title: texts.adminTransfer,
                  subtitle: texts.adminTransferRowText,
                  onTap: () => _openLast(
                    context,
                    TransferPage(communityId: communityId),
                    dissolves: false,
                  ),
                ),
              if (actions.contains(CommunityAction.dissolve))
                SectionRow(
                  key: const Key('manage.dissolve'),
                  title: texts.adminDissolve,
                  danger: true,
                  opens: true,
                  onTap: () => _openLast(
                    context,
                    DissolvePage(communityId: communityId),
                    dissolves: true,
                  ),
                ),
            ],
          ),
      ],
    );
  }

  /// What members reported, with how much of it waits.
  Widget _reports(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return OpenReportsCount(
      communityId: communityId,
      builder: (context, count) => SectionRow(
        key: const Key('manage.reports'),
        title: texts.reportsReceived,
        subtitle: texts.reportsReceivedText,
        trailing: count == 0
            ? null
            : CountBadge(count: count, semanticLabel: texts.reportsToDo(count)),
        onTap: () => openPage<void>(
          context,
          ReceivedReportsPage(communityId: communityId),
        ),
      ),
    );
  }
}

/// The way to the [ManagePage] from the profile of [community], with how much
/// waits there. For the owner and the admins.
class ManageRow extends StatelessWidget {
  const ManageRow({
    super.key,
    required this.community,
    required this.onDissolved,
  });

  /// The community.
  final CommunityView community;

  /// Called once the user has dissolved it. This widget is gone by then.
  final VoidCallback onDissolved;

  Future<void> _onTap(BuildContext context) async {
    final dissolved = await openPage<bool>(
      context,
      ManagePage(communityId: community.communityId),
    );
    if (dissolved ?? false) onDissolved();
  }

  @override
  Widget build(BuildContext context) => OpenReportsCount(
    communityId: community.communityId,
    builder: (context, reports) {
      final texts = CommunityAdminLocalizations.of(context);
      final count = community.applications + waitingCount(community) + reports;
      return SectionRow(
        key: const Key('profile.manage'),
        title: texts.adminManage,
        trailing: count == 0
            ? null
            : CountBadge(count: count, semanticLabel: texts.adminToDo(count)),
        onTap: () => _onTap(context),
      );
    },
  );
}
