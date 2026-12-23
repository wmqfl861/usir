// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// One community in the list: for a member, whether what is in it is
/// encrypted, what has not been read and what waits; for anybody else, where
/// they are with it and since when.
class CommunityRow extends StatelessWidget {
  const CommunityRow({super.key, required this.community, required this.onTap});

  /// The community.
  final CommunityView community;

  /// Opens it.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!;
    final colors = UsirColors.of(context);
    final state = stateText(context, community);
    final muted = community.mute?.muted ?? false;
    return ListRow(
      leading: CommunityAvatar.of(community, size: ListRow.leadingSize),
      title: communityName(context, community.name),
      time: switch (community.sinceMs) {
        final since? => listTime(
          context,
          DateTime.fromMillisecondsSinceEpoch(since),
        ),
        null => null,
      },
      below: [
        if (state != null)
          Text(state, style: style.copyWith(color: colors.muted))
        else ...[
          _About(community: community),
          for (final (text, tone) in _waiting(context))
            Text(text, style: style.copyWith(color: tone.ink(colors))),
        ],
      ],
      trailing: muted || community.unread > 0
          ? UnreadBadge(
              count: community.unread,
              semanticLabel: texts.communitiesUnread(community.unread),
              muted: muted,
              mutedLabel: texts.communitiesMuted,
            )
          : null,
      onTap: onTap,
    );
  }

  /// What waits for the user, or what the user waits for.
  List<(String, Tone)> _waiting(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return [
      if (community.applications > 0)
        (texts.communitiesToReview(community.applications), Tone.info),
      if (community.hints.any((h) => h is CommunityHint_ServerUnreachable))
        (texts.communitiesServerDown, Tone.warning),
      if (community.hints.any((h) => h is CommunityHint_ServiceDevice))
        (texts.communitiesServiceDevice, Tone.warning),
      if (community.channels.any((c) => c.access is ChannelAccess_Waiting))
        (texts.communitiesHandover, Tone.info),
    ];
  }
}

/// The user's role, if it is a special one, and whether the content is
/// encrypted. It is never cut: whoever writes there has to know.
class _About extends StatelessWidget {
  const _About({required this.community});

  final CommunityView community;

  @override
  Widget build(BuildContext context) {
    final muted = UsirColors.of(context).muted;
    final mode = community.joinMode;
    return Text.rich(
      TextSpan(
        children: [
          if (community.role != CommunityRole.member)
            TextSpan(text: roleText(context, community.role)),
          if (community.role != CommunityRole.member && mode != null)
            const TextSpan(text: ' · '),
          if (mode != null) ...[
            WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Padding(
                padding: const EdgeInsetsDirectional.only(end: 2),
                child: Icon(mode.icon, size: 14, color: muted),
              ),
            ),
            TextSpan(text: mode.mark(context)),
          ],
        ],
      ),
      style: Theme.of(context).textTheme.bodyMedium!.copyWith(color: muted),
    );
  }
}
