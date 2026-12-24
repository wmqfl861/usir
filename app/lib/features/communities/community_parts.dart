// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../common/common.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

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

/// Says that the operator of its server is closing a community, when it will
/// be dissolved, and what that means for the user.
class ClosingNotice extends StatelessWidget {
  /// For a member of the community.
  const ClosingNotice.inside({
    super.key,
    required this.dissolvesAtMs,
    this.onWhy,
  }) : _inside = true;

  /// For somebody who wants to join it.
  const ClosingNotice.outside({super.key, required this.dissolvesAtMs})
    : _inside = false,
      onWhy = null;

  /// When the community will be dissolved.
  final int dissolvesAtMs;

  /// Opens why the operator is closing it, for the owner; without it the
  /// notice does not offer that.
  final VoidCallback? onWhy;

  final bool _inside;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return NoticeCard(
      tone: Tone.warning,
      title: texts.communitiesClosing,
      text: closingText(context, dissolvesAtMs, inside: _inside),
      actions: [
        if (onWhy != null)
          UsirButton(
            key: const Key('closing.why'),
            label: texts.communitiesClosingWhy,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: onWhy,
          ),
      ],
    );
  }
}

/// Says the same above the channels of the community.
class ClosingBanner extends StatelessWidget {
  const ClosingBanner({super.key, required this.dissolvesAtMs, this.onWhy});

  /// When the community will be dissolved.
  final int dissolvesAtMs;

  /// As [ClosingNotice.onWhy].
  final VoidCallback? onWhy;

  @override
  Widget build(BuildContext context) => StatusBanner(
    text: CommunitiesLocalizations.of(context)
        .communitiesClosingBanner(_timeOf(context, dissolvesAtMs)),
    onTap: onWhy,
  );
}

/// What goes below the words that a community is being closed, for a member
/// or for somebody who is not [inside].
String closingText(
  BuildContext context,
  int dissolvesAtMs, {
  bool inside = true,
}) {
  final texts = CommunitiesLocalizations.of(context);
  return [
    texts.communitiesClosingText(_timeOf(context, dissolvesAtMs)),
    inside ? texts.communitiesClosingInside : texts.communitiesClosingOutside,
  ].join('\n');
}

String _timeOf(BuildContext context, int ms) =>
    fullTime(context, DateTime.fromMillisecondsSinceEpoch(ms));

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
