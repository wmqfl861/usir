// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../community_admin/closing_page.dart';
import '../community_admin/manage_page.dart';
import '../me/setting_rows.dart';
import '../reports/l10n/reports_localizations.dart';
import '../reports/operator_report_page.dart';
import '../reports/sent_reports_page.dart';
import 'community_link_page.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'members_page.dart';
import 'nickname_page.dart';
import 'own_picture_page.dart';

/// What a community is, for those who are in it: who else is, how people
/// join, what is encrypted, how long messages stay, and the way out.
class CommunityProfilePage extends StatefulWidget {
  const CommunityProfilePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<CommunityProfilePage> createState() => _CommunityProfilePageState();
}

class _CommunityProfilePageState extends State<CommunityProfilePage> {
  final _leave = UserAction();

  @override
  void dispose() {
    _leave.dispose();
    super.dispose();
  }

  Future<void> _onLeave(CommunityView community) async {
    final texts = CommunitiesLocalizations.of(context);
    final communities = CoreScope.of(context).communities();
    final sure = await confirm(
      context,
      title: texts.communitiesLeaveTitle(
        communityName(context, community.name),
      ),
      text: community.joinMode == JoinMode.open
          ? texts.communitiesLeaveOpenText
          : texts.communitiesLeaveText,
      confirmLabel: texts.communitiesLeaveNow,
      danger: true,
    );
    if (!sure) return;
    final left = await _leave.run(
      () => communities.leaveCommunity(communityId: community.communityId),
    );
    if (!left || !mounted) return;
    toast(context, texts.communitiesLeftNow);
    // The page below says what there is outside.
    closePageOf<void>(context);
  }

  /// The page below says what is left.
  void _onDissolved() {
    if (mounted) closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: widget.communityId,
    membersOnly: true,
    builder: (context, community) => ReadOnlyValue(
      builder: (context, readOnly) =>
          _page(context, community, readOnly: readOnly),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final description = community.description?.trim() ?? '';
    final dissolvesAtMs = community.dissolvesAtMs;
    final fixed =
        readOnly ||
        !community.actions.contains(CommunityAction.setCommunityProfile);
    return UsirPage(
      title: texts.communitiesProfile,
      banner: const AccountBanner(),
      children: [
        CommunityHeader(community: community),
        if (dissolvesAtMs != null)
          ClosingNotice.inside(
            key: const Key('profile.closing'),
            dissolvesAtMs: dissolvesAtMs,
            onWhy: whyClosing(context, community),
          ),
        if (community.hints.any((h) => h is CommunityHint_ServerUnreachable))
          NoticeCard(
            key: const Key('profile.serverDown'),
            tone: Tone.warning,
            title: texts.communitiesServerDown,
            text: texts.communitiesServerDownText,
          ),
        if (community.hints.any((h) => h is CommunityHint_ServiceDevice))
          NoticeCard(
            key: const Key('profile.serviceDevice'),
            tone: Tone.warning,
            title: texts.communitiesServiceDevice,
            text: texts.communitiesServiceDeviceText,
          ),
        if (outsidersWarning(context, community) case final warning?)
          NoticeCard(
            key: const Key('profile.outsiders'),
            tone: Tone.warning,
            title: warning.title,
            text: warning.text,
          ),
        if (description.isNotEmpty)
          CommunityDescription(
            title: texts.communitiesDescription,
            text: description,
          ),
        Section(
          children: [
            if (community.role != CommunityRole.member)
              ManageRow(community: community, onDissolved: _onDissolved),
            SectionRow(
              key: const Key('profile.members'),
              title: texts.communitiesMembers,
              onTap: () => openPage<void>(
                context,
                MembersPage(communityId: community.communityId),
              ),
            ),
            NicknameRow(community: community, readOnly: fixed),
            OwnPictureRow(community: community, readOnly: fixed),
            // Nobody gets in with it while the community is being closed.
            if (community.link != null && dissolvesAtMs == null)
              SectionRow(
                key: const Key('profile.code'),
                title: texts.communitiesCodeRow,
                subtitle: texts.communitiesCodeRowText,
                onTap: () => openPage<void>(
                  context,
                  CommunityLinkPage(communityId: community.communityId),
                ),
              ),
          ],
        ),
        if (community.joinMode case final mode?) JoinModeNotice(mode: mode),
        Section(children: _rows(context, community)),
        if (community.mute case final mute?)
          LoggedInValue(
            builder: (context, loggedIn) =>
                _notifications(context, mute, loggedIn: loggedIn),
          ),
        Section(
          children: [
            SectionRow(
              key: const Key('profile.reports'),
              title: ReportsLocalizations.of(context).reportsMine,
              subtitle: ReportsLocalizations.of(context).reportsMineText,
              onTap: () => openPage<void>(
                context,
                SentReportsPage(communityId: community.communityId),
              ),
            ),
            if (community.role != CommunityRole.owner)
              ReportCommunityRow(community: community, readOnly: readOnly),
          ],
        ),
        if (community.actions.contains(CommunityAction.leave))
          Column(
            spacing: Gaps.m,
            children: [
              Section(
                children: [
                  LoggedInValue(
                    builder: (context, loggedIn) => SectionRow(
                      key: const Key('profile.leave'),
                      title: texts.communitiesLeave,
                      danger: loggedIn,
                      onTap: loggedIn ? () => _onLeave(community) : null,
                    ),
                  ),
                ],
              ),
              ActionError(action: _leave, describe: memberErrorText),
            ],
          )
        else if (community.role == CommunityRole.owner)
          NoticeCard(
            text: dissolvesAtMs == null
                ? texts.communitiesOwnerStays
                : texts.communitiesOwnerStaysClosing,
          ),
      ],
    );
  }

  /// The notifications of the whole community. Only where nothing is
  /// encrypted can the server tell who is mentioned, so only there is the
  /// second switch.
  Widget _notifications(
    BuildContext context,
    MuteState mute, {
    required bool loggedIn,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    Future<void> Function(bool)? changes(
      Future<void> Function(Community community, bool value) change,
    ) => loggedIn
        ? (value) => withCommunity(
            CoreScope.of(context),
            widget.communityId,
            (community) => change(community, value),
          )
        : null;
    return Section(
      children: [
        SettingSwitch(
          key: const Key('profile.mute'),
          title: texts.communitiesMute,
          subtitle: texts.communitiesMuteText,
          value: mute.muted,
          onChange: changes(
            (community, muted) => community.setMuted(muted: muted),
          ),
          describe: memberErrorText,
        ),
        if (mute.mentions case final mentions? when mute.muted)
          SettingSwitch(
            key: const Key('profile.mentions'),
            title: texts.communitiesMentions,
            value: mentions,
            onChange: changes(
              (community, enabled) =>
                  community.setMentionAlerts(enabled: enabled),
            ),
            describe: memberErrorText,
          ),
      ],
    );
  }

  List<Widget> _rows(BuildContext context, CommunityView community) {
    final texts = CommunitiesLocalizations.of(context);
    final days = [
      for (final hint in community.hints)
        if (hint case CommunityHint_Retention(:final days)) days,
    ].firstOrNull;
    return [
      SectionRow(
        title: texts.communitiesRole,
        value: roleText(context, community.role),
      ),
      if (community.joinMode case final mode?)
        SectionRow(
          title: texts.communitiesJoinMode,
          value: mode.label(context),
        ),
      if (days != null)
        SectionRow(
          title: texts.communitiesRetention,
          value: texts.communitiesRetentionDays(days),
          subtitle: texts.communitiesRetentionText,
        ),
      if (community.settings case final settings?)
        SectionRow(
          title: texts.communitiesHistory,
          value: settings.historyVisible
              ? texts.communitiesYes
              : texts.communitiesNo,
        ),
    ];
  }
}
