// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'picture_editor.dart';

/// The picture that the user has in [community] alone, and the way to change
/// it.
class OwnPictureRow extends StatelessWidget {
  const OwnPictureRow({
    super.key,
    required this.community,
    required this.readOnly,
  });

  /// The community.
  final CommunityView community;

  /// Whether nothing can be changed now.
  final bool readOnly;

  static const double _size = 32;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final picture = community.ownAvatar;
    return SectionRow(
      key: const Key('community.picture'),
      title: texts.communitiesOwnPicture,
      value: picture == null ? texts.communitiesNicknameNone : null,
      trailing: picture == null
          ? null
          : Semantics(
              label: texts.communitiesOwnPictureThere,
              child: Avatar(
                id: community.communityId,
                name: community.nickname,
                image: CorePicture.maybe(context, picture, width: _size),
                size: _size,
              ),
            ),
      onTap: readOnly
          ? null
          : () => openPage<void>(
              context,
              OwnPicturePage(communityId: community.communityId),
            ),
    );
  }
}

/// Lets the user have another picture in a community than everywhere else,
/// or go back to the one of the account.
class OwnPicturePage extends StatelessWidget {
  const OwnPicturePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => CoreValue(
        stream: (core) => core.settings().ownProfile(),
        builder: (context, profile) =>
            _page(context, community, profile, readOnly: readOnly),
      ),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community,
    OwnProfile? profile, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final core = CoreScope.of(context);
    const size = ProfileHeader.avatarSize;
    final own = community.ownAvatar;
    final name = communityName(context, community.name);
    return UsirPage(
      title: texts.communitiesOwnPicture,
      banner: const AccountBanner(),
      children: [
        PictureEditor(
          kind: AvatarKind.person,
          // As the others see the user here.
          avatar: Avatar(
            id: profile?.userId ?? communityId,
            name: community.nickname ?? profile?.name,
            image: CorePicture.maybe(
              context,
              own ?? profile?.avatar,
              width: size,
            ),
            size: size,
          ),
          text: own == null
              ? texts.communitiesOwnPictureNoneText(name)
              : texts.communitiesOwnPictureText(name),
          hasPicture: own != null,
          locked: readOnly,
          onChange: (path) => withCommunity(
            core,
            communityId,
            (community) => community.setAvatar(path: path),
          ),
          describe: memberErrorText,
          changed: texts.communitiesOwnPictureChanged,
          removed: texts.communitiesOwnPictureRemoved,
        ),
        NoticeCard(
          title: texts.communitiesOwnPictureNote,
          text: texts.communitiesNicknameNoteText,
        ),
      ],
    );
  }
}
