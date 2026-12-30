// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/create_page.dart';
import '../communities/l10n/communities_localizations.dart';
import '../communities/picture_editor.dart';
import 'changes.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// Lets the owner of a community change its picture, its name and what it
/// says about itself. The picture changes at once, the texts together.
class EditProfilePage extends StatefulWidget {
  const EditProfilePage({super.key, required this.community});

  /// The community, as it is when the page opens.
  final CommunityView community;

  @override
  State<EditProfilePage> createState() => _EditProfilePageState();
}

class _EditProfilePageState extends State<EditProfilePage> {
  late final _name = TextEditingController(text: widget.community.name);
  late final _description = TextEditingController(
    text: widget.community.description,
  );

  @override
  void dispose() {
    _name.dispose();
    _description.dispose();
    super.dispose();
  }

  /// What would change in [community]; nothing while a text does not fit.
  List<CommunityChange> _changes(CommunityView community) {
    final name = _name.text.trim();
    final description = _description.text.trim();
    if (name.isEmpty ||
        isTooLong(name, CreateCommunityPage.maxName) ||
        isTooLong(description, CreateCommunityPage.maxDescription)) {
      return const [];
    }
    return [
      if (name != community.name) CommunityChange.name(name: name),
      if (description != (community.description?.trim() ?? ''))
        CommunityChange.description(
          description: description.isEmpty ? null : description,
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final communities = CommunitiesLocalizations.of(context);
    final core = CoreScope.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_name, _description]),
      builder: (context, _) => SettingPage(
        communityId: widget.community.communityId,
        title: texts.adminProfile,
        needs: CommunityAction.editProfile,
        part: null,
        builder: (context, community, {required locked}) => [
          PictureEditor(
            kind: AvatarKind.community,
            avatar: CommunityAvatar.of(
              community,
              size: ProfileHeader.avatarSize,
            ),
            hasPicture: community.avatar != null,
            locked: locked,
            onChange: (path) => changeCommunity(
              core,
              community.communityId,
              CommunityChange.picture(path: path),
            ),
            describe: (context, error) => error.code == unconfirmed.code
                ? texts.adminUnconfirmed
                : changeErrorText(context, error),
            changed: texts.adminPictureChanged,
            removed: texts.adminPictureRemoved,
          ),
          LabeledField(
            label: communities.communitiesName,
            field: (label) => TextField(
              key: const Key('profile.name'),
              controller: _name,
              enabled: !locked,
              textInputAction: TextInputAction.next,
              decoration: InputDecoration(
                label: label,
                errorText: tooLongText(
                  context,
                  _name.text,
                  CreateCommunityPage.maxName,
                ),
              ),
            ),
          ),
          LabeledField(
            label: communities.communitiesDescriptionField,
            field: (label) => TextField(
              key: const Key('profile.description'),
              controller: _description,
              enabled: !locked,
              minLines: 3,
              maxLines: 8,
              textCapitalization: TextCapitalization.sentences,
              decoration: InputDecoration(
                label: label,
                alignLabelWithHint: true,
                errorText: tooLongText(
                  context,
                  _description.text,
                  CreateCommunityPage.maxDescription,
                ),
              ),
            ),
          ),
          NoticeCard(text: texts.adminProfileText),
        ],
        actions: (context, community) => [
          SettingAction(
            name: 'save',
            label: communities.communitiesSave,
            changes: _changes(community),
            done: texts.adminSaved,
          ),
        ],
      ),
    );
  }
}
