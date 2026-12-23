// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../messages/chat_actions.dart';
import '../messages/chat_texts.dart';
import '../messages/compose_request_page.dart';
import '../messages/l10n/messages_localizations.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'member_parts.dart';
import 'nickname_page.dart';

/// What the user sees of a member of a community, and what they can do: ask
/// for a private chat, or block them. Only the owner and the admins see the
/// account here.
class MemberPage extends StatefulWidget {
  const MemberPage({
    super.key,
    required this.communityId,
    required this.memberId,
  });

  /// The community.
  final String communityId;

  /// The member's handle in its list, as in [MemberEntry.handle].
  final String memberId;

  @override
  State<MemberPage> createState() => _MemberPageState();
}

class _MemberPageState extends State<MemberPage> {
  final _block = UserAction();

  ChatTarget get _target => ChatTarget.member(
    communityId: widget.communityId,
    memberId: widget.memberId,
  );

  @override
  void dispose() {
    _block.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: widget.communityId,
      membersOnly: true,
      builder: (context, community) {
        final texts = CommunitiesLocalizations.of(context);
        return MembersValue(
          communityId: widget.communityId,
          frame: (body) =>
              UsirPage.custom(title: texts.communitiesMember, body: body),
          builder: (context, members) {
            final member = members
                .where((member) => member.handle == widget.memberId)
                .firstOrNull;
            if (member == null) {
              return UsirPage.custom(
                title: texts.communitiesMember,
                body: PagePlaceholder(
                  icon: Icons.person_off_outlined,
                  title: texts.communitiesMemberGone,
                ),
              );
            }
            return _page(context, community, member, readOnly: readOnly);
          },
        );
      },
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community,
    MemberEntry member, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final muted = mutedText(context, member);
    final role = roleText(context, member.role);
    return UsirPage(
      title: texts.communitiesMember,
      banner: readOnly ? StatusBanner(text: texts.communitiesReadOnly) : null,
      children: [
        ProfileHeader(
          avatar: MemberAvatar(member: member, size: ProfileHeader.avatarSize),
          name: memberName(context, member.displayName),
          // Who is only invited is nothing in the community yet.
          line: member.invited
              ? null
              : member.isMe
              ? '${texts.communitiesMe} · $role'
              : role,
        ),
        if (muted != null) NoticeCard(tone: Tone.warning, text: muted),
        if (member.invited)
          NoticeCard(
            title: texts.communitiesMemberInvited,
            text: texts.communitiesMemberInvitedText,
          ),
        if (member.userId case final account?)
          Section(
            footer: texts.communitiesAccountIdText,
            children: [
              CopyRow(title: texts.communitiesAccountId, value: account),
            ],
          ),
        if (member.isMe)
          _nickname(context, community, readOnly: readOnly)
        else ...[
          if (!member.invited)
            UsirButton(
              key: const Key('member.chat'),
              label: texts.communitiesStartChat,
              onPressed: readOnly
                  ? null
                  : () => openPage<void>(
                      context,
                      ComposeRequestPage(
                        target: _target,
                        name: plainName(member.displayName),
                      ),
                    ),
            ),
          _blocking(context, member, readOnly: readOnly),
        ],
      ],
    );
  }

  Widget _nickname(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) => Section(
    children: [NicknameRow(community: community, readOnly: readOnly)],
  );

  Widget _blocking(
    BuildContext context,
    MemberEntry member, {
    required bool readOnly,
  }) => Column(
    spacing: Gaps.m,
    children: [
      Section(
        children: [
          SectionRow(
            key: const Key('member.block'),
            title: MessagesLocalizations.of(context).messagesBlock,
            danger: !readOnly,
            onTap: readOnly
                ? null
                : () => blockAccount(
                    context,
                    _block,
                    _target,
                    name: memberName(context, member.displayName),
                  ),
          ),
        ],
      ),
      ActionError(action: _block, describe: chatErrorText),
    ],
  );
}
