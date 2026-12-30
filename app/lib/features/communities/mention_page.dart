// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../conversation/l10n/conversation_localizations.dart';
import '../conversation/mentioning.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'member_parts.dart';

/// Where the user chooses whom a message in a channel mentions. It closes
/// with who it is, as a [Mentioned].
class MentionPage extends StatelessWidget {
  const MentionPage({
    super.key,
    required this.communityId,
    required this.everyone,
  });

  /// The community.
  final String communityId;

  /// Whether the user may mention all of them at once.
  final bool everyone;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => UsirPage.custom(
        title: texts.communitiesMention,
        body: MembersValue(
          communityId: communityId,
          builder: (context, members) {
            final others = members.where((one) => !one.isMe && !one.invited);
            if (others.isEmpty) {
              return PagePlaceholder(
                icon: Icons.group_outlined,
                title: texts.communitiesMentionNobody,
              );
            }
            return MemberFinder(
              // Only the owner and the admins have the account IDs.
              byAccount: community.role != CommunityRole.member,
              builder: (context, field, fits) => ContentWidth(
                child: Column(
                  children: [
                    field,
                    if (everyone) _everyone(context),
                    Expanded(child: _list(context, others.where(fits))),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }

  Widget _everyone(BuildContext context) => ListRow(
    key: const Key('mention.everyone'),
    leading: const RowIcon(icon: Icons.groups_outlined),
    title: CommunitiesLocalizations.of(context).communitiesMentionEveryone,
    wholeTitle: true,
    onTap: () => _choose(
      context,
      const MentionTarget.everyone(),
      ConversationLocalizations.of(context).conversationEveryone,
    ),
  );

  Widget _list(BuildContext context, Iterable<MemberEntry> members) {
    final texts = CommunitiesLocalizations.of(context);
    bool leads(MemberEntry member) => member.role != CommunityRole.member;
    return MemberGroups(
      groups: [
        (
          heading: texts.communitiesTeamCount,
          members: members.where(leads).toList(),
          note: null,
        ),
        (
          heading: texts.communitiesOthersCount,
          members: members.where((member) => !leads(member)).toList(),
          note: null,
        ),
      ],
      onChosen: (member) => _choose(
        context,
        MentionTarget.member(memberId: member.handle),
        memberName(context, member.displayName),
      ),
    );
  }

  void _choose(BuildContext context, MentionTarget target, String name) =>
      closePage<Mentioned>(context, (target: target, name: name));
}
