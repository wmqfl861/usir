// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../common/common.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// The picture of a member, in the same colour as beside their messages.
class MemberAvatar extends StatelessWidget {
  const MemberAvatar({super.key, required this.member, required this.size});

  /// The member.
  final MemberEntry member;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    id: member.handle,
    name: member.displayName,
    image: CorePicture.maybe(context, member.avatar, width: size),
    size: size,
  );
}

/// One member in the list: the nickname, what they are in the community, and
/// for the owner and the admins the account.
class MemberRow extends StatelessWidget {
  const MemberRow({super.key, required this.member, required this.onTap});

  /// The member.
  final MemberEntry member;

  /// Opens the page about them.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final muted = mutedText(context, member);
    return ListRow(
      leading: MemberAvatar(member: member, size: ListRow.leadingSize),
      title: memberName(context, member.displayName),
      line: switch (member.userId) {
        null => null,
        final id => TextSpan(text: id),
      },
      below: [
        if (muted != null)
          Text(
            muted,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: Tone.warning.ink(UsirColors.of(context))),
          ),
      ],
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.xs,
        children: [
          if (member.isMe) Tag(label: texts.communitiesMe),
          if (member.role != CommunityRole.member)
            Tag(label: roleText(context, member.role), tone: Tone.info),
        ],
      ),
      onTap: onTap,
    );
  }
}

/// Until when a member cannot write, for the member and for those who can
/// lift it; it is nobody else's business.
String? mutedText(BuildContext context, MemberEntry member) {
  final until = member.mutedUntilMs;
  if (until == null || until <= clock.now().millisecondsSinceEpoch) return null;
  if (!member.isMe && !member.actions.contains(MemberAction.unmute)) {
    return null;
  }
  return CommunitiesLocalizations.of(context).communitiesMutedUntil(
    fullTime(context, DateTime.fromMillisecondsSinceEpoch(until)),
  );
}
