// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import 'community_texts.dart';

/// The picture of a community.
class CommunityAvatar extends StatelessWidget {
  const CommunityAvatar({
    super.key,
    required this.communityId,
    required this.name,
    required this.avatar,
    required this.size,
  });

  /// The picture of a community of the account. One that the user is only
  /// invited to has none: fetching it would tell the server that somebody
  /// looks at the invitation, and anybody can send those.
  CommunityAvatar.of(CommunityView community, {super.key, required this.size})
    : communityId = community.communityId,
      name = community.name,
      avatar = community.state is CommunityState_Invited
          ? null
          : community.avatar;

  /// The community, which decides the colour.
  final String communityId;

  /// Its name, for the letter.
  final String? name;

  /// Its picture, an `mxc://` address.
  final String? avatar;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    kind: AvatarKind.community,
    id: communityId,
    name: name,
    image: CorePicture.maybe(context, avatar, width: size),
    size: size,
  );
}

/// The picture, the name and the server of [community], at the top of its
/// pages.
class CommunityHeader extends StatelessWidget {
  const CommunityHeader({super.key, required this.community});

  /// The community.
  final CommunityView community;

  @override
  Widget build(BuildContext context) => ProfileHeader(
    avatar: CommunityAvatar.of(community, size: ProfileHeader.avatarSize),
    name: communityName(context, community.name),
    line: community.serverName,
  );
}

/// What a community says about itself, under a [title].
class CommunityDescription extends StatelessWidget {
  const CommunityDescription({
    super.key,
    required this.title,
    required this.text,
  });

  /// Whose words they are.
  final String title;

  /// The words.
  final String text;

  @override
  Widget build(BuildContext context) => Section(
    title: title,
    children: [
      Padding(
        padding: const EdgeInsets.all(Gaps.l),
        // As long as the servers allow, whoever wrote it.
        child: Text(cutTo(1000, text.trim())),
      ),
    ],
  );
}

/// Whether everybody can join a community and read it, on a line about it:
/// the mark of its [mode], with something [before] and [after] it. It is
/// never cut: whoever writes there has to know.
class JoinModeLine extends StatelessWidget {
  const JoinModeLine({
    super.key,
    required this.mode,
    this.before,
    this.after,
    this.inherits = false,
  });

  /// How people join it.
  final JoinMode mode;

  /// What comes first, such as the user's role.
  final String? before;

  /// What comes last.
  final String? after;

  /// Whether it looks like the text around it, as below the title of a page,
  /// and not like an explanation.
  final bool inherits;

  @override
  Widget build(BuildContext context) {
    final style = inherits
        ? DefaultTextStyle.of(context).style
        : Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted);
    return Text.rich(
      TextSpan(
        children: [
          if (before case final before?) TextSpan(text: '$before · '),
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: Padding(
              padding: const EdgeInsetsDirectional.only(end: 2),
              child: Icon(mode.icon, size: style.fontSize, color: style.color),
            ),
          ),
          TextSpan(text: mode.mark(context)),
          if (after case final after?) TextSpan(text: ' · $after'),
        ],
      ),
      style: style,
    );
  }
}

/// Says how people join a community and what that means for its content.
class JoinModeNotice extends StatelessWidget {
  const JoinModeNotice({super.key, required this.mode});

  /// How they join.
  final JoinMode mode;

  @override
  Widget build(BuildContext context) => NoticeCard(
    tone: mode == JoinMode.open ? Tone.warning : Tone.info,
    title: mode.mark(context),
    text: mode.text(context),
  );
}
