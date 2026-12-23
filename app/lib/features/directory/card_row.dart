// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/directory.dart';
import '../../design/design.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/directory_localizations.dart';

/// A community that the directory found: what it is about, whether anybody
/// can join and read it, and how large it is.
class DirectoryCardRow extends StatelessWidget {
  const DirectoryCardRow({
    super.key,
    required this.card,
    this.community,
    required this.onTap,
  });

  /// What the directory says of it.
  final DirectoryCard card;

  /// The community as the account has it, if it has it.
  final CommunityView? community;

  /// Opens it.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final colors = UsirColors.of(context);
    final styles = Theme.of(context).textTheme;
    final muted = styles.bodyMedium!.copyWith(color: colors.muted);
    final description = card.description?.trim() ?? '';
    final standing = switch (community) {
      null => null,
      CommunityView(state: CommunityState_Member()) =>
        DirectoryLocalizations.of(context).directoryJoined,
      final community => stateText(context, community),
    };
    return Material(
      color: colors.surface,
      child: MergeSemantics(
        child: Semantics(
          button: true,
          child: InkWell(
            onTap: onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Gaps.l,
                vertical: Gaps.m,
              ),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Gaps.m,
                children: [
                  CommunityAvatar(
                    communityId: card.communityId,
                    name: card.name,
                    avatar: card.avatar,
                    size: ListRow.leadingSize,
                  ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 2,
                      children: [
                        Text(
                          communityName(context, card.name),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: styles.titleMedium,
                        ),
                        JoinModeLine(
                          mode: card.joinMode,
                          after: card.joinMode == JoinMode.open
                              ? null
                              : card.joinMode.label(context),
                        ),
                        Text(
                          '${texts.communitiesMemberCount(card.memberCount)}'
                          ' · ${card.serverName}',
                          style: muted,
                        ),
                        if (description.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(top: Gaps.xs),
                            child: Text(
                              description,
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                              style: styles.bodyMedium,
                            ),
                          ),
                        if (card.tags.isNotEmpty)
                          Text(
                            [for (final tag in card.tags) '#$tag'].join('  '),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: muted,
                          ),
                        if (standing != null)
                          Padding(
                            padding: const EdgeInsets.only(top: Gaps.xs),
                            child: Tag(label: standing),
                          ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
