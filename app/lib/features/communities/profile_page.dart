// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../me/setting_rows.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// What a community is, for those who are in it: how people join, what is
/// encrypted, how long messages stay, and the way out.
class CommunityProfilePage extends StatefulWidget {
  const CommunityProfilePage({super.key, required this.community});

  /// The community.
  final CommunityView community;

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

  Future<void> _onLeave() async {
    final texts = CommunitiesLocalizations.of(context);
    final communities = CoreScope.of(context).communities();
    final community = widget.community;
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
    await _leave.run(
      () => communities.leaveCommunity(communityId: community.communityId),
    );
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => _page(context, readOnly: readOnly),
  );

  Widget _page(BuildContext context, {required bool readOnly}) {
    final texts = CommunitiesLocalizations.of(context);
    final community = widget.community;
    final description = community.description?.trim() ?? '';
    return UsirPage(
      title: texts.communitiesProfile,
      banner: readOnly ? StatusBanner(text: texts.communitiesReadOnly) : null,
      children: [
        CommunityHeader(community: community),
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
        if (description.isNotEmpty)
          CommunityDescription(
            title: texts.communitiesDescription,
            text: description,
          ),
        if (community.joinMode case final mode?) JoinModeNotice(mode: mode),
        Section(children: _rows(context)),
        if (community.mute case final mute?)
          _notifications(context, mute, readOnly: readOnly),
        if (community.actions.contains(CommunityAction.leave))
          Column(
            spacing: Gaps.m,
            children: [
              Section(
                children: [
                  SectionRow(
                    key: const Key('profile.leave'),
                    title: texts.communitiesLeave,
                    danger: !readOnly,
                    onTap: readOnly ? null : _onLeave,
                  ),
                ],
              ),
              ActionError(action: _leave, describe: communityErrorText),
            ],
          )
        else if (community.role == CommunityRole.owner)
          NoticeCard(text: texts.communitiesOwnerStays),
      ],
    );
  }

  /// The notifications of the whole community. Only where nothing is
  /// encrypted can the server tell who is mentioned, so only there is the
  /// second switch.
  Widget _notifications(
    BuildContext context,
    MuteState mute, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    Future<void> Function(bool)? changes(
      Future<void> Function(Community community, bool value) change,
    ) => readOnly
        ? null
        : (value) async {
            final community = await CoreScope.of(context)
                .communities()
                .openCommunity(communityId: widget.community.communityId);
            try {
              await change(community, value);
            } finally {
              community.dispose();
            }
          };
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
          describe: communityErrorText,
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
            describe: communityErrorText,
          ),
      ],
    );
  }

  List<Widget> _rows(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final community = widget.community;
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
