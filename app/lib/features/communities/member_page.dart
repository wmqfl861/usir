// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../community_admin/member_actions.dart';
import '../messages/chat_actions.dart';
import '../messages/chat_texts.dart';
import '../messages/compose_request_page.dart';
import '../messages/l10n/messages_localizations.dart';
import '../messages/verify_in_person_page.dart';
import '../reports/l10n/reports_localizations.dart';
import '../reports/report_page.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'member_parts.dart';
import 'nickname_page.dart';
import 'own_picture_page.dart';

/// What the user sees of a member of a community, and what they can do: ask
/// for a private chat, report them or block them. Only the owner and the
/// admins see the account here, and what they can do to the member in the
/// community.
class MemberPage extends StatefulWidget {
  const MemberPage({
    super.key,
    required this.communityId,
    required this.memberId,
    this.name,
  });

  /// The community.
  final String communityId;

  /// The member's handle in its list, as in [MemberEntry.handle].
  final String memberId;

  /// The nickname that the user knows them by, for when they are no longer in
  /// the community.
  final String? name;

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

  void _onDone(String said) {
    if (mounted) toast(context, said);
  }

  void _onOut(String said) {
    if (!mounted) return;
    toast(context, said);
    closePageOf<void>(context);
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
            return member == null
                ? _gonePage(context, community, readOnly: readOnly)
                : _page(context, community, member, readOnly: readOnly);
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
      banner: const AccountBanner(),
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
          Section(
            children: [
              NicknameRow(community: community, readOnly: readOnly),
              OwnPictureRow(community: community, readOnly: readOnly),
            ],
          )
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
                        name: member.displayName,
                      ),
                    ),
            ),
          if (member.actions.isNotEmpty)
            MemberActions(
              community: community,
              member: member,
              readOnly: readOnly,
              onDone: _onDone,
              onOut: _onOut,
            ),
          Section(
            children: [
              LoggedInValue(
                builder: (context, loggedIn) => SectionRow(
                  key: const Key('member.verify'),
                  title: MessagesLocalizations.of(context).messagesVerify,
                  subtitle: MessagesLocalizations.of(context).messagesVerifyRow,
                  onTap: loggedIn
                      ? () => openPage<void>(
                          context,
                          VerifyInPersonPage(
                            contact: ContactRef.member(
                              communityId: widget.communityId,
                              memberId: widget.memberId,
                            ),
                            name: member.displayName,
                            userId: member.userId,
                          ),
                          modal: true,
                        )
                      : null,
                ),
              ),
            ],
          ),
          _against(
            context,
            community,
            member.displayName,
            account: member.userId,
            // Somebody who is not in the community yet did nothing in it.
            reports: !member.invited,
            readOnly: readOnly,
          ),
        ],
      ],
    );
  }

  /// Somebody who left, or was removed, after they wrote something: the user
  /// can still report them and keep them away.
  Widget _gonePage(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    return UsirPage(
      title: texts.communitiesMember,
      banner: const AccountBanner(),
      children: [
        ProfileHeader(
          avatar: Avatar(
            id: widget.memberId,
            name: widget.name,
            size: ProfileHeader.avatarSize,
          ),
          name: memberName(context, widget.name),
        ),
        NoticeCard(text: texts.communitiesMemberGone),
        _against(
          context,
          community,
          widget.name,
          account: null,
          reports: true,
          readOnly: readOnly,
        ),
      ],
    );
  }

  /// What the user can do against somebody who bothers them, whose [account]
  /// this phone may not know.
  Widget _against(
    BuildContext context,
    CommunityView community,
    String? name, {
    required String? account,
    required bool reports,
    required bool readOnly,
  }) => Column(
    spacing: Gaps.m,
    children: [
      Section(
        children: [
          if (reports && community.actions.contains(CommunityAction.report))
            SectionRow(
              key: const Key('member.report'),
              title: ReportsLocalizations.of(context).reportsReport,
              onTap: readOnly
                  ? null
                  : () => openPage<void>(
                      context,
                      ReportPage(
                        community: community,
                        subject: ReportedMember(
                          handle: widget.memberId,
                          name: name,
                        ),
                      ),
                    ),
            ),
          LoggedInValue(
            builder: (context, loggedIn) => SectionRow(
              key: const Key('member.block'),
              title: MessagesLocalizations.of(context).messagesBlock,
              danger: loggedIn,
              onTap: loggedIn
                  ? () => blockAccount(
                      context,
                      _block,
                      _target,
                      name: memberName(context, name),
                      userId: account,
                    )
                  : null,
            ),
          ),
        ],
      ),
      ActionError(action: _block, describe: chatErrorText),
    ],
  );
}
