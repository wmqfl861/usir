// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'changes.dart';
import 'edit_channels_page.dart';
import 'edit_profile_page.dart';
import 'join_mode_page.dart';
import 'join_question_page.dart';
import 'l10n/community_admin_localizations.dart';
import 'listing_page.dart';
import 'retention_page.dart';

/// How [community] is set up, and the way to change it. Only its owner may:
/// there is nothing here for the admins.
class SettingsSection extends StatelessWidget {
  const SettingsSection({
    super.key,
    required this.community,
    required this.readOnly,
  });

  /// The community.
  final CommunityView community;

  /// Whether nothing can be changed now.
  final bool readOnly;

  /// Whether there is anything here for the user.
  static bool hasAny(CommunityView community) =>
      community.actions.any(_all.contains);

  static const _all = {
    CommunityAction.editProfile,
    CommunityAction.manageChannels,
    CommunityAction.changeJoinMode,
    CommunityAction.editJoinQuestion,
    CommunityAction.changeRetention,
    CommunityAction.changeHistoryVisibility,
    CommunityAction.changeFileUploaders,
    CommunityAction.editListing,
  };

  @override
  Widget build(BuildContext context) => Section(
    title: CommunityAdminLocalizations.of(context).adminSettings,
    children: [..._rows(context), ..._switches(context)],
  );

  bool _may(CommunityAction action) => community.actions.contains(action);

  List<Widget> _rows(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final communities = CommunitiesLocalizations.of(context);
    final id = community.communityId;
    final settings = community.settings;
    final question = settings?.joinQuestion?.trim() ?? '';
    Widget row(
      String name, {
      required String title,
      String? subtitle,
      String? value,
      required Widget page,
    }) => SectionRow(
      key: Key('manage.$name'),
      title: title,
      subtitle: subtitle,
      value: value,
      onTap: () => openPage<bool>(context, page),
    );
    return [
      if (_may(CommunityAction.editProfile))
        row(
          'profile',
          title: texts.adminProfile,
          page: EditProfilePage(community: community),
        ),
      if (_may(CommunityAction.manageChannels))
        row(
          'channels',
          title: texts.adminChannels,
          subtitle: texts.adminChannelsRowText,
          page: EditChannelsPage(communityId: id),
        ),
      if (_may(CommunityAction.changeJoinMode))
        row(
          'joinMode',
          title: communities.communitiesJoinMode,
          value: community.joinMode?.label(context),
          page: JoinModePage(communityId: id),
        ),
      // Only applicants are asked anything.
      if (_may(CommunityAction.editJoinQuestion) &&
          community.joinMode == JoinMode.approval)
        row(
          'question',
          title: texts.adminQuestion,
          subtitle: question.isEmpty ? null : cutTo(60, question),
          value: question.isEmpty ? texts.adminQuestionNone : null,
          page: JoinQuestionPage(community: community),
        ),
      if (_may(CommunityAction.changeRetention))
        row(
          'retention',
          title: communities.communitiesRetention,
          value: settings == null
              ? null
              : communities.communitiesRetentionDays(settings.retentionDays),
          page: RetentionPage(communityId: id),
        ),
      if (_may(CommunityAction.editListing))
        row(
          'listing',
          title: texts.adminListing,
          value: settings?.listing?.listed ?? false
              ? texts.adminListingOn
              : texts.adminListingOff,
          page: ListingPage(community: community),
        ),
    ];
  }

  List<Widget> _switches(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final settings = community.settings;
    if (settings == null) return const [];
    return [
      if (_may(CommunityAction.changeHistoryVisibility))
        CommunitySwitch(
          key: const Key('manage.history'),
          community: community,
          part: CommunityPart.settings,
          title: CommunitiesLocalizations.of(context).communitiesHistory,
          subtitle: texts.adminHistoryText(community.joinMode?.name ?? ''),
          value: settings.historyVisible,
          change: (visible) => CommunityChange.historyVisible(visible: visible),
          readOnly: readOnly,
        ),
      if (_may(CommunityAction.changeFileUploaders))
        CommunitySwitch(
          key: const Key('manage.uploads'),
          community: community,
          part: CommunityPart.settings,
          title: texts.adminUploads,
          subtitle: texts.adminUploadsText,
          value: settings.fileUploaders == FileUploaders.members,
          change: (all) => CommunityChange.fileUploaders(
            uploaders: all ? FileUploaders.members : FileUploaders.admins,
          ),
          readOnly: readOnly,
        ),
    ];
  }
}
