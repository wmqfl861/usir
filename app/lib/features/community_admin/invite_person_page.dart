// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../messages/contact_texts.dart';
import '../messages/l10n/messages_localizations.dart';
import '../messages/person_parts.dart';
import 'admin_page.dart';
import 'invite_run_view.dart';
import 'invite_runs.dart';
import 'l10n/community_admin_localizations.dart';

/// Whom a scanned code or a pasted link names, and the button that invites
/// them into a community.
///
/// In an encrypted community the invitation hands over the earlier messages,
/// so the page first finds out what it can about who that is, and offers
/// nothing while anything speaks against it.
class InvitePersonPage extends StatefulWidget {
  const InvitePersonPage({
    super.key,
    required this.communityId,
    required this.link,
    required this.target,
  });

  /// The community.
  final String communityId;

  /// The link, or the content of the QR code.
  final String link;

  /// What the core library made of it.
  final LinkTarget_User target;

  @override
  State<InvitePersonPage> createState() => _InvitePersonPageState();
}

class _InvitePersonPageState extends State<InvitePersonPage> {
  late InviteRuns _runs;

  late final InviteOrder _order = (
    kind: InviteKind.invitation,
    communityId: widget.communityId,
    userId: widget.target.userId,
    appliedAtMs: null,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _runs = InviteRuns.of(context);
  }

  @override
  void dispose() {
    _runs.forgetEnded((order) => order == _order);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: widget.communityId,
      membersOnly: true,
      builder: (context, community) => MembersValue(
        communityId: widget.communityId,
        frame: (body) => _frame(community, body),
        builder: (context, members) => CoreList<ChatSummary, ChatListDiff>(
          stream: (core) => core.chats().chatList(),
          apply: applyChatChange,
          builder: (context, chats) => chats == null
              ? _frame(community, const PageLoading())
              : ListenableBuilder(
                  listenable: _runs,
                  builder: (context, _) => _page(
                    context,
                    community,
                    members
                        .where(
                          (member) => member.userId == widget.target.userId,
                        )
                        .firstOrNull,
                    chats
                        .where(
                          (chat) => chat.peerUserId == widget.target.userId,
                        )
                        .firstOrNull,
                    readOnly: readOnly,
                  ),
                ),
        ),
      ),
    ),
  );

  Widget _frame(CommunityView community, Widget body) => AdminPage.custom(
    community: community,
    title: CommunityAdminLocalizations.of(context).adminInvite,
    body: body,
  );

  /// The page; [member] is their entry in the community, if there is one,
  /// and [chat] the private chat with them.
  Widget _page(
    BuildContext context,
    CommunityView community,
    MemberEntry? member,
    ChatSummary? chat, {
    required bool readOnly,
  }) {
    final name = chat?.peerName ?? member?.displayName;
    return AdminPage(
      community: community,
      title: CommunityAdminLocalizations.of(context).adminInvite,
      children: [
        PersonHead(target: widget.target, name: name),
        ..._below(context, community, member, name, readOnly: readOnly),
      ],
    );
  }

  List<Widget> _below(
    BuildContext context,
    CommunityView community,
    MemberEntry? member,
    String? name, {
    required bool readOnly,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    if (_runs[_order] case final run?) {
      return [
        InviteRunView(
          order: _order,
          run: run,
          name: name,
          sent: texts.adminInviteSent,
        ),
        if (run.complete)
          UsirButton(
            key: const Key('invite.next'),
            label: texts.adminInviteNext,
            rank: ButtonRank.secondary,
            onPressed: () => closePage(context),
          ),
      ];
    }
    if (member != null && member.isMe) {
      return [
        NoticeCard(text: MessagesLocalizations.of(context).messagesStartSelf),
      ];
    }
    if (member != null && !member.invited) {
      return [NoticeCard(text: texts.adminIsMember)];
    }
    if (!community.actions.contains(CommunityAction.invite)) {
      return [
        NoticeCard(title: texts.adminInviteOff, text: texts.adminInviteOffText),
      ];
    }
    final isOpen = community.joinMode == JoinMode.open;
    final invite = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        UsirButton(
          key: const Key('invite.send'),
          label: member == null
              ? texts.adminInviteSend
              : texts.adminInviteAgain,
          rank: member == null ? ButtonRank.primary : ButtonRank.secondary,
          onPressed: readOnly ? null : () => _runs.start(_order),
        ),
        Text(
          isOpen
              ? texts.adminInviteOpen
              : community.settings?.historyVisible ?? true
              ? texts.adminInviteGives
              : texts.adminInviteGivesLess,
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
      ],
    );
    return [
      if (member != null) NoticeCard(text: texts.adminIsInvited),
      if (isOpen)
        invite
      else
        LinkedIdentity(
          link: widget.link,
          target: widget.target,
          name: name,
          below: (context, identity) =>
              identity.reachable && !identity.linkMismatch ? invite : null,
        ),
    ];
  }
}
